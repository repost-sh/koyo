//! The harnesses' files, the same on every device of the pool (`docs/hosts.md` 5.2): each
//! listed file (`list`) is a record of kind `file`, named `<harness>/<path under its folder>`,
//! whose value is its contents, by their hash, with whether it runs as a program, or that it's
//! removed; a listed key of a file a harness shares, as the `mcpServers` of Claude Code's global
//! config, is one record, its JSON. The gateway's process finds the harnesses' folders where the
//! person's login shell says, watches the list on its own machine (`watch`), records what changed
//! there, follows the pool's records, and writes here what other devices changed (`write`), each
//! step as `reconcile` decides from what the file holds here, what this device last synced of
//! it, and the pool's record.
//!
//! On start the whole list is read (`scan`) and every name decided; after each burst of changes
//! here only the names changed are decided, and the whole list is read again only when a folder
//! or a link on it comes or goes, or the system couldn't say what changed. The records the
//! gateway takes are decided as they come, those that came together at once. What changed here
//! is recorded together, saved and passed on as one. One thread does it all, so a change here
//! and one from the pool are decided one after the other. A file this thread writes is seen
//! changed and decided again, and is found in step: nothing is recorded back. A record is
//! stamped with the file's modification time, so the later change wins wherever two devices
//! meet, a device back from away or newly joined among them.
//!
//! The harnesses themselves, each device's version of each and installing the pool's, are
//! `versions'`.
//!
//! It runs in the login environment of its user's shell, read once (`koyo_daemon::login`): the
//! home it names (`list::Home`), and the `PATH` the harnesses and their installers are found
//! on.

mod install;
mod list;
mod reconcile;
mod scan;
mod versions;
mod write;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use crossbeam_channel::{Receiver, select};
use koyo_gateway_control::kinds::FILE;
use koyo_gateway_control::{Followed, Key, Record, Sha256, Value};

use self::list::{Home, Is, Place};
use self::reconcile::{Step, Synced, decide, says};
use self::scan::{Found, Holds, Led, Local, Scanner, Seen, copy_hashing, keyed};
use crate::following::HeldRecords;
use crate::gateway::{Gateway, Over, Writing};
use crate::watch::{Burst, Changed, Watch, canonical, settle};

/// What this device last synced, in the gateway's folder.
const SYNCED_FILE: &str = "harness-files.json";

/// A listed name to decide: where it is here, and what it is.
type Seeing = (String, Place, Seen);

/// Keeps the harnesses of the user this process runs as, and their files, in step with the
/// pool's records, in the user's login environment `login`, on threads of their own, for as
/// long as the daemon runs: one keeps the files, another the harnesses' versions.
pub fn start(gateway: &Arc<Gateway>, login: &[(OsString, OsString)]) {
    if let Err(error) = versions::start(Arc::clone(gateway), login.to_vec()) {
        log::error!("couldn't keep the harnesses' versions: {error}");
    }
    let files = Files::start(Arc::clone(gateway), login).and_then(|(files, heard, seen)| {
        koyo_daemon::spawn("gateway-harness-files", move || files.run(&heard, &seen))
            .map_err(|error| error.to_string())
    });
    if let Err(error) = files {
        log::error!("couldn't keep the harnesses' files: {error}");
    }
}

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

/// The thread that keeps the files in step.
struct Files {
    gateway: Arc<Gateway>,
    home: Home,
    /// The pool's records of the files, as the gateway holds them.
    held: HeldRecords,
    synced: Synced,
    scanner: Scanner,
    watch: Watch,
    /// What the last read of the whole list found.
    found: Found,
}

impl Files {
    /// The files of the home the login environment `login` names, what was synced of them, the
    /// records followed and each change to them, and a watch of the files, whose changes come.
    fn start(
        gateway: Arc<Gateway>,
        login: &[(OsString, OsString)],
    ) -> Result<(Files, Receiver<Followed>, Receiver<Changed>), String> {
        let root = gateway.config.dir.root().to_owned();
        let home = Home::of(root.parent().unwrap_or(&root), login)?;
        let synced = Synced::load(root.join(SYNCED_FILE))
            .map_err(|error| format!("couldn't read what was synced: {error}"))?;
        let (changes, seen) = crossbeam_channel::unbounded();
        let watch = Watch::new(changes).map_err(|error| format!("couldn't watch: {error}"))?;
        let (held, heard) = HeldRecords::follow(&gateway, &[FILE]);
        let files = Files {
            gateway,
            home,
            held,
            synced,
            scanner: Scanner::default(),
            watch,
            found: Found::default(),
        };
        Ok((files, heard, seen))
    }

    fn run(mut self, heard: &Receiver<Followed>, seen: &Receiver<Changed>) {
        self.everything();
        loop {
            select! {
                recv(heard) -> change => {
                    let Ok(change) = change else {
                        break;
                    };
                    let taken = self.held.take(change, heard);
                    let names = taken.into_iter().map(|key| key.name.as_str().to_owned());
                    self.decide_names(names.collect());
                }
                recv(seen) -> first => {
                    let Ok(first) = first else {
                        break;
                    };
                    self.changed(&settle(first, seen));
                }
            }
        }
        log::warn!("stopped keeping the harnesses' files");
    }

    /// Decides what `burst` changed here: the names it changed, or the whole list again when a
    /// folder or a link on it came or went, or what changed isn't known.
    fn changed(&mut self, burst: &Burst) {
        if burst.unknown {
            return self.everything();
        }
        let mut decided = BTreeSet::new();
        for path in &burst.paths {
            match self.named(path) {
                Named::Names(names) => decided.extend(names),
                Named::Shape => return self.everything(),
                Named::Nothing => {}
            }
        }
        self.decide_names(decided);
        self.arm();
    }

    /// What the changed `path` is on the list.
    fn named(&self, path: &Path) -> Named {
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
                Is::Folder(dir, _) => self.named_under(path, &canonical(dir), &entry.name),
            };
            if !matches!(named, Named::Nothing) {
                return named;
            }
        }
        for (target, led) in &self.found.led_to {
            let named = match led {
                Led::File(name) => named_file(path, target, name),
                Led::Folder(start) => self.named_under(path, target, start),
            };
            if !matches!(named, Named::Nothing) {
                return named;
            }
        }
        Named::Nothing
    }

    /// What the changed `path` is in the folder `dir`, whose files' names start with `start`.
    fn named_under(&self, path: &Path, dir: &Path, start: &str) -> Named {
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
            Err(_) if self.knows(&name) => Named::Names(vec![name]),
            Err(_) => {
                let folder = format!("{name}/");
                let under = self.known().any(|known| known.starts_with(&folder));
                if under { Named::Shape } else { Named::Nothing }
            }
        }
    }

    /// Every name this thread knows of: found here, held of the pool, or last synced.
    fn known(&self) -> impl Iterator<Item = &str> {
        (self.found.files.keys().map(String::as_str))
            .chain(self.held.of_kind(&FILE).map(|(name, _)| name))
            .chain(self.synced.names().map(String::as_str))
    }

    fn knows(&self, name: &str) -> bool {
        self.known().any(|known| known == name)
    }

    /// Decides `names` as they are here now.
    fn decide_names(&mut self, names: BTreeSet<String>) {
        let seeing = (names.into_iter())
            .filter_map(|name| {
                let place = self.home.list.place(&name)?;
                let seen = self.scanner.seen(&self.home, &place);
                Some((name, place, seen))
            })
            .collect();
        self.decide_all(seeing);
    }

    /// Reads the whole list again and decides every name here, in the pool or last synced.
    fn everything(&mut self) {
        self.found = self.scanner.scan(&self.home);
        let names: BTreeSet<String> = self.known().map(str::to_owned).collect();
        let seeing = (names.into_iter())
            .filter_map(|name| {
                let place = self.home.list.place(&name)?;
                let seen = self.found.seen(&name);
                Some((name, place, seen))
            })
            .collect();
        self.decide_all(seeing);
        self.arm();
    }

    /// Watches the list as it is now: each listed file, and each place a listed key's file may
    /// be, alone; each listed folder whole; and what the links found lead to.
    fn arm(&mut self) {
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
        self.watch.arm(&paths, &whole);
    }

    /// Does with each name, at its place, seen here as it is, what `reconcile` says: writes here
    /// what the pool says, and records together what changed here.
    fn decide_all(&mut self, seeing: Vec<Seeing>) {
        let mut changed = Vec::new();
        for (name, place, seen) in seeing {
            let local = match seen {
                Seen::Here(local) => Some(local),
                Seen::Absent => None,
                Seen::Unknown => continue,
            };
            let file = place.file(&self.home);
            let record = self.held.get(&FILE, &name);
            match decide(local.as_ref(), self.synced.get(&name, &file), record) {
                Step::Nothing => {}
                Step::Agreed(holds) => self.synced.set(&name, &file, holds),
                Step::Record => changed.push((name, place, file, local)),
                Step::Take => {
                    let taken = record.map(|record| self.take(&place, record));
                    match taken {
                        Some(Ok(holds)) => self.synced.set(&name, &file, holds),
                        Some(Err(error)) => log::warn!("{name}: {error}"),
                        None => {}
                    }
                }
            }
        }
        self.record(changed);
        self.synced.save();
    }

    /// Records, together, what each name `changed` holds here, or that it's gone.
    fn record(&mut self, changed: Vec<(String, Place, PathBuf, Option<Local>)>) {
        if changed.is_empty() {
            return;
        }
        let mut writings = Vec::with_capacity(changed.len());
        let mut noted = Vec::with_capacity(changed.len());
        for (name, place, file, local) in changed {
            match self.writing(&name, &place, local.as_ref()) {
                Ok((writing, holds)) => {
                    writings.push(writing);
                    noted.push((name, file, holds));
                }
                Err(error) => log::warn!("{name}: {error}"),
            }
        }
        let held_now = match self.gateway.write_records(writings) {
            Ok(held_now) => held_now,
            Err(failure) => return log::warn!("couldn't record the harnesses' files: {failure}"),
        };
        log::info!("recorded {} of the harnesses' files", noted.len());
        for ((name, file, holds), record) in noted.into_iter().zip(held_now) {
            if says(&record).is_ok_and(|said| said == holds) {
                self.synced.set(&name, &file, holds);
            } else {
                log::info!("{name} changed in the pool meanwhile, which is decided as it comes");
            }
        }
    }

    /// The record of `name`, at `place`, saying what it holds here, `local`, or that it's gone,
    /// written over the pool's record of it this thread decided from; and what it says it
    /// holds.
    fn writing(
        &self,
        name: &str,
        place: &Place,
        local: Option<&Local>,
    ) -> Result<(Writing, Option<Holds>), String> {
        let key = Key {
            kind: FILE,
            name: name.parse()?,
        };
        let over = Over::Seen(self.held.get(&FILE, name).cloned());
        let Some(local) = local else {
            let removed = Writing {
                key,
                value: Value::Removed,
                contents: None,
                changed: None,
                over,
            };
            return Ok((removed, None));
        };
        let kept = |error: io::Error| format!("couldn't keep its contents: {error}");
        let mut temp = self.gateway.contents.temp().map_err(kept)?;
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
        let executable = local.holds.executable;
        let writing = Writing {
            key,
            value: Value::Contents {
                sha256,
                size,
                executable,
            },
            contents: Some(temp.whole().map_err(kept)?),
            changed: Some(local.modified),
            over,
        };
        Ok((writing, Some(Holds { sha256, executable })))
    }

    /// Writes at `place` what `record` says: what it holds now.
    fn take(&self, place: &Place, record: &Record) -> Result<Option<Holds>, String> {
        let said = says(record)?;
        let env = &self.home.env;
        match (place, said) {
            (Place::File { path, .. }, Some(holds)) => {
                write::put(env, path, &self.contents(holds.sha256)?, holds.executable)?;
            }
            (Place::File { path, top }, None) => write::remove(path, top.as_deref())
                .map_err(|error| format!("couldn't remove {}: {error}", path.display()))?,
            (Place::Key { file, key }, Some(holds)) => {
                write::key(env, *file, key, Some(&self.contents(holds.sha256)?))?;
            }
            (Place::Key { file, key }, None) => write::key(env, *file, key, None)?,
        }
        log::debug!("wrote {} as {} said", record.key().name.as_str(), record.device());
        Ok(said)
    }

    /// The contents `sha256`, which the gateway holds as it holds a record naming them.
    fn contents(&self, sha256: Sha256) -> Result<Vec<u8>, String> {
        let (mut file, size) = (self.gateway.contents.read(&sha256))
            .map_err(|error| format!("couldn't read the contents {sha256}: {error}"))?
            .ok_or_else(|| format!("the contents {sha256} went with a later record"))?;
        let mut contents = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
        file.read_to_end(&mut contents)
            .map_err(|error| format!("couldn't read the contents {sha256}: {error}"))?;
        Ok(contents)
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
