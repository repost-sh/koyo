//! A host's files (`docs/hosts.md` 5.2, One way, from the main machine): the gateway takes its
//! main machine's records of the listed files alone and writes what they say, whole, into the
//! folders of Koyo's copies on the host, as what a process started there is given finds them
//! (`koyo_daemon::harnesses::Copies`), never the person's: a file at its place, a removal removing
//! it, and `mcpServers` spliced into the Claude Code copy's `.claude.json` under Claude Code's own
//! lock. It writes a record only when it isn't what it last wrote of it (`reconcile`), so a change
//! the copies make on the host stays until the main machine's next change of the file. A record
//! dropped, as its device leaves the pool, changes nothing. A host records no files: what it
//! recorded before it followed a main machine, it records removed.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::Read as _;
use std::path::Path;

use koyo_daemon::harnesses::{Copies, Harness};
use koyo_gateway_control::kinds::FILE;
use koyo_gateway_control::{DeviceId, Key, Record, Sha256, Value};

use super::list::{Home, Place};
use super::reconcile::{Synced, says};
use super::scan::Holds;
use super::{Shared, named, write};
use crate::gateway::{Over, Writing};

/// What a host last wrote, in the gateway's folder.
const SYNCED_FILE: &str = "harness-files.json";

/// Writing a main machine's files into Koyo's copies on a host.
pub struct Taking {
    /// The main machine, whose records alone are taken.
    main: DeviceId,
    /// The copies' folders.
    home: Home,
    synced: Synced,
}

impl Taking {
    /// The files of `main`, written into the copies of the data folder `data` as a process
    /// started on the host with the login environment `login` finds them, with what was last
    /// written in the gateway's folder `root`.
    pub fn new(
        main: DeviceId,
        data: &Path,
        root: &Path,
        login: &[(OsString, OsString)],
    ) -> Result<Taking, String> {
        let environment = Copies::in_data(data).environment(login);
        let synced = Synced::load(root.join(SYNCED_FILE))
            .map_err(|error| format!("couldn't read what was written: {error}"))?;
        Ok(Taking {
            main,
            home: Home::of(data, &environment, &Harness::ON_HOSTS)?,
            synced,
        })
    }

    /// Records removed each file this device recorded, then writes each of the main machine's
    /// records not written yet.
    pub fn everything(&mut self, shared: &mut Shared) {
        shared.watch.arm(&BTreeSet::new(), &BTreeSet::new());
        withdraw(shared);
        let main = format!("{}/", self.main);
        let names: Vec<String> = (shared.held.of_kind(&FILE))
            .filter(|(name, _)| name.starts_with(&main))
            .map(|(name, _)| name.to_owned())
            .collect();
        self.take_all(shared, names);
    }

    /// Writes what each record named `names` says, those of the main machine still held.
    pub fn take_all(&mut self, shared: &Shared, names: impl IntoIterator<Item = String>) {
        let main = format!("{}/", self.main);
        for name in names {
            let Some(listed) = name.strip_prefix(&main) else {
                continue;
            };
            let (Some(place), Some(record)) =
                (self.home.list.place(listed), shared.held.get(&FILE, &name))
            else {
                continue;
            };
            let file = place.file(&self.home);
            let said = match says(record) {
                Ok(said) => said,
                Err(error) => {
                    log::warn!("{error}");
                    continue;
                }
            };
            if said == self.synced.get(listed, &file) {
                continue;
            }
            match self.take(shared, &place, said) {
                Ok(()) => self.synced.set(listed, &file, said),
                Err(error) => log::warn!("{listed}: {error}"),
            }
        }
        self.synced.save();
    }

    /// Writes at `place` what a record `said`.
    fn take(&self, shared: &Shared, place: &Place, said: Option<Holds>) -> Result<(), String> {
        let env = &self.home.env;
        match (place, said) {
            (Place::File { path, .. }, Some(holds)) => {
                write::put(env, path, &contents(shared, holds.sha256)?, holds.executable)
            }
            (Place::File { path, top }, None) => write::remove(path, top.as_deref())
                .map_err(|error| format!("couldn't remove {}: {error}", path.display())),
            (Place::Key { file, key }, Some(holds)) => {
                write::key(env, *file, key, Some(&contents(shared, holds.sha256)?))
            }
            (Place::Key { file, key }, None) => write::key(env, *file, key, None),
        }
    }
}

/// The contents `sha256`, which the gateway holds as it holds a record naming them.
fn contents(shared: &Shared, sha256: Sha256) -> Result<Vec<u8>, String> {
    let (mut file, size) = (shared.gateway.contents.read(&sha256))
        .map_err(|error| format!("couldn't read the contents {sha256}: {error}"))?
        .ok_or_else(|| format!("the contents {sha256} went with a later record"))?;
    let mut contents = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    file.read_to_end(&mut contents)
        .map_err(|error| format!("couldn't read the contents {sha256}: {error}"))?;
    Ok(contents)
}

/// Records removed, together, each file this device's records say it has.
fn withdraw(shared: &Shared) {
    let mine = named(&shared.device, "");
    let writings: Vec<Writing> = (shared.held.of_kind(&FILE))
        .filter(|(name, record)| name.starts_with(&mine) && *record.value() != Value::Removed)
        .filter_map(|(name, record)| {
            let key = Key {
                kind: FILE,
                name: name.parse().ok()?,
            };
            Some(Writing {
                key,
                value: Value::Removed,
                contents: None,
                changed: None,
                over: Over::Seen(Some(Record::clone(record))),
            })
        })
        .collect();
    if writings.is_empty() {
        return;
    }
    let count = writings.len();
    match shared.gateway.write_records(writings) {
        Ok(_) => log::info!("recorded removed {count} files this host recorded as a main machine"),
        Err(failure) => log::warn!("couldn't record this host's files removed: {failure}"),
    }
}
