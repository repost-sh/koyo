//! A main machine's files (`docs/hosts.md` 5.2, One way, from the main machine): the gateway
//! watches the listed files of the person's home on its own machine, as their login shell finds
//! them, and records what changed there, each file a record named after this device, which only
//! it writes, and writes nothing on its machine.
//!
//! On start the whole list is read (`scan`) and every name decided; after each burst of changes
//! here only the names changed are decided, and the whole list is read again only when a folder
//! or a link on it comes or goes, or the system couldn't say what changed. What changed here is
//! recorded together, saved and passed on as one. A record is stamped with the file's
//! modification time.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::Path;

use koyo_daemon::harnesses::Harness;
use koyo_gateway_control::kinds::FILE;
use koyo_gateway_control::{Key, Value};

use super::list::{Home, Is, Place};
use super::reconcile::recorded;
use super::scan::{Found, Led, Local, Scanner, Seen, copy_hashing, keyed};
use super::{Shared, named};
use crate::gateway::{Over, Writing};
use crate::watch::{Burst, canonical};

/// What a changed path is on the list.
enum Named {
    /// The listed names it is.
    Names(Vec<String>),
    /// A folder or a link on the list, or on the way to it, came, went or changed: the list is
    /// read whole.
    Shape,
    /// Nothing on the list.
    Nothing,
}

/// Recording the person's files on a main machine.
pub struct Recording {
    home: Home,
    scanner: Scanner,
    /// What the last read of the whole list found.
    found: Found,
}

impl Recording {
    /// The files of every harness in the home the login environment `login` names, Claude
    /// Code's read with the accounts store of the data folder `data`.
    pub fn new(data: &Path, login: &[(OsString, OsString)]) -> Result<Recording, String> {
        Ok(Recording {
            home: Home::of(data, login, &Harness::ALL)?,
            scanner: Scanner::default(),
            found: Found::default(),
        })
    }

    /// Decides what `burst` changed here: the names it changed, or the whole list again when a
    /// folder or a link on it came or went, or what changed isn't known.
    pub fn changed(&mut self, shared: &mut Shared, burst: &Burst) {
        if burst.unknown {
            return self.everything(shared);
        }
        let mut decided = BTreeSet::new();
        for path in &burst.paths {
            match self.named(shared, path) {
                Named::Names(names) => decided.extend(names),
                Named::Shape => return self.everything(shared),
                Named::Nothing => {}
            }
        }
        self.decide_names(shared, decided);
        self.arm(shared);
    }

    /// What the changed `path` is on the list.
    fn named(&self, shared: &Shared, path: &Path) -> Named {
        for entry in self.home.list.entries() {
            let named = match &entry.is {
                Is::File(file) => named_file(path, &canonical(file), &entry.name),
                Is::Key(file, _) => {
                    let sought = file.sought(&self.home.env);
                    if sought.iter().any(|place| place == path) {
                        Named::Names(vec![entry.name])
                    } else if sought.iter().any(|place| place.starts_with(path)) {
                        Named::Shape
                    } else {
                        Named::Nothing
                    }
                }
                Is::Folder(dir, _) => self.named_under(shared, path, &canonical(dir), &entry.name),
            };
            if !matches!(named, Named::Nothing) {
                return named;
            }
        }
        for (target, led) in &self.found.led_to {
            let named = match led {
                Led::File(name) => named_file(path, target, name),
                Led::Folder(start) => self.named_under(shared, path, target, start),
            };
            if !matches!(named, Named::Nothing) {
                return named;
            }
        }
        Named::Nothing
    }

    /// What the changed `path` is in the folder `dir`, whose files' names start with `start`.
    fn named_under(&self, shared: &Shared, path: &Path, dir: &Path, start: &str) -> Named {
        if dir.starts_with(path) {
            return Named::Shape;
        }
        let Some(within) = path.strip_prefix(dir).ok().and_then(Path::to_str) else {
            return Named::Nothing;
        };
        let name = format!("{start}/{within}");
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() => Named::Names(vec![name]),
            Ok(_) => Named::Shape,
            Err(_) if self.known(shared).any(|known| known == name) => Named::Names(vec![name]),
            Err(_) => {
                let folder = format!("{name}/");
                let under = self.known(shared).any(|known| known.starts_with(&folder));
                if under { Named::Shape } else { Named::Nothing }
            }
        }
    }

    /// Every name it knows of: found here, or recorded by this device.
    fn known<'a>(&'a self, shared: &'a Shared) -> impl Iterator<Item = &'a str> {
        let found = self.found.files.keys().map(String::as_str);
        found.chain(shared.own_names())
    }

    /// Decides `names` as they are here now.
    pub fn decide_names(&mut self, shared: &mut Shared, names: BTreeSet<String>) {
        let seeing = (names.into_iter())
            .filter_map(|name| {
                let place = self.home.list.place(&name)?;
                let seen = self.scanner.seen(&self.home, &place);
                Some((name, place, seen))
            })
            .collect();
        self.decide_all(shared, seeing);
    }

    /// Reads the whole list again and decides every name here or recorded by this device.
    pub fn everything(&mut self, shared: &mut Shared) {
        self.found = self.scanner.scan(&self.home);
        let names: BTreeSet<String> = self.known(shared).map(str::to_owned).collect();
        let seeing = (names.into_iter())
            .filter_map(|name| {
                let place = self.home.list.place(&name)?;
                let seen = self.found.seen(&name);
                Some((name, place, seen))
            })
            .collect();
        self.decide_all(shared, seeing);
        self.arm(shared);
    }

    /// Watches the list as it is now: each listed file, and each place a listed key's file may
    /// be, alone; each listed folder whole; and what the links found lead to.
    fn arm(&self, shared: &mut Shared) {
        let mut paths = BTreeSet::new();
        let mut whole = BTreeSet::new();
        for entry in self.home.list.entries() {
            match entry.is {
                Is::File(file) => {
                    paths.insert(file);
                }
                Is::Key(file, _) => paths.extend(file.sought(&self.home.env)),
                Is::Folder(dir, _) => {
                    whole.insert(dir);
                }
            }
        }
        for (target, led) in &self.found.led_to {
            match led {
                Led::File(_) => paths.insert(target.clone()),
                Led::Folder(_) => whole.insert(target.clone()),
            };
        }
        shared.watch.arm(&paths, &whole);
    }

    /// Records together each name, at its place, seen here as it is, whose record says
    /// otherwise.
    fn decide_all(&self, shared: &mut Shared, seeing: Vec<(String, Place, Seen)>) {
        let mut changed = Vec::new();
        for (name, place, seen) in seeing {
            let local = match seen {
                Seen::Here(local) => Some(local),
                Seen::Absent => None,
                Seen::Unknown => continue,
            };
            let own = shared.own(&name);
            if recorded(local.map(|local| local.holds), own) {
                match self.writing(shared, &name, &place, local.as_ref()) {
                    Ok(writing) => changed.push(writing),
                    Err(error) => log::warn!("{name}: {error}"),
                }
            }
        }
        if changed.is_empty() {
            return;
        }
        let count = changed.len();
        match shared.gateway.write_records(changed) {
            Ok(_) => log::info!("recorded {count} of the harnesses' files"),
            Err(failure) => log::warn!("couldn't record the harnesses' files: {failure}"),
        }
    }

    /// The record of `name`, at `place`, saying what it holds here, `local`, or that it's gone,
    /// written over this device's record of it this thread decided from.
    fn writing(
        &self,
        shared: &Shared,
        name: &str,
        place: &Place,
        local: Option<&Local>,
    ) -> Result<Writing, String> {
        let key = Key {
            kind: FILE,
            name: named(&shared.device, name).parse()?,
        };
        let over = Over::Seen(shared.own(name).cloned());
        let Some(local) = local else {
            return Ok(Writing {
                key,
                value: Value::Removed,
                contents: None,
                changed: None,
                over,
            });
        };
        let kept = |error: io::Error| format!("couldn't keep its contents: {error}");
        let mut temp = shared.gateway.contents.temp().map_err(kept)?;
        let (sha256, size) = match place {
            Place::File { path, .. } => {
                let file = File::open(path)
                    .map_err(|error| format!("couldn't read {}: {error}", path.display()))?;
                copy_hashing(file, &mut temp.file).map_err(kept)?
            }
            Place::Key { file, key } => {
                let bytes = keyed(&self.home, *file, key)?
                    .map(|(_, bytes)| bytes)
                    .ok_or_else(|| format!("{key} went meanwhile"))?;
                copy_hashing(bytes.as_slice(), &mut temp.file).map_err(kept)?
            }
        };
        Ok(Writing {
            key,
            value: Value::Contents {
                sha256,
                size,
                executable: local.holds.executable,
            },
            contents: Some(temp.whole().map_err(kept)?),
            changed: Some(local.modified),
            over,
        })
    }
}

/// What the changed `path` is to the listed file `file`, whose name is `name`.
fn named_file(path: &Path, file: &Path, name: &str) -> Named {
    if file == path {
        Named::Names(vec![name.to_owned()])
    } else if file.starts_with(path) {
        Named::Shape
    } else {
        Named::Nothing
    }
}
