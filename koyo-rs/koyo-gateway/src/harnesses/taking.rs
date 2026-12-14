//! A host's files (`docs/hosts.md` 5.2, One way, from the main machine): the gateway takes its
//! main machine's records of the listed files alone and writes what they say, whole, into the
//! folders of Koyo's copies on the host, as what a process started there is given finds them
//! (`koyo_daemon::harnesses::Copies`), never the person's: a file at its place, a removal removing
//! it, and `mcpServers` spliced into the Claude Code copy's `.claude.json` under Claude Code's own
//! lock. It writes a record only when it isn't what it last wrote of it ([`Synced`], a file in the
//! gateway's folder), so a change the copies make on the host stays until the main machine's next
//! change of the file. What it wrote counts only at the place it wrote it: once a copy's folder
//! moves, its files there are new. A record dropped, as its device leaves the pool, changes
//! nothing. A host records no files.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use koyo_agent_wire::harness::Harness;
use koyo_daemon::harnesses::{Copies, on_hosts};
use koyo_gateway_control::kinds::FILE;
use koyo_gateway_control::{DeviceId, GatewayDir, Sha256, kept};
use serde::{Deserialize, Serialize};

use super::list::{Home, Place};
use super::scan::{Holds, says};
use super::{Shared, named, write};

/// Writing a main machine's files into Koyo's copies on a host.
pub struct Taking {
    /// The main machine, whose records alone are taken.
    pub main: DeviceId,
    /// The copies' folders.
    home: Home,
    synced: Synced,
}

impl Taking {
    /// The files of `main`, written into the copies of the data folder `data` as a process
    /// started on the host with the login environment `login` finds them, with what was last
    /// written kept in the gateway's folder `dir`.
    pub fn new(
        main: DeviceId,
        data: &Path,
        dir: &GatewayDir,
        login: &[(OsString, OsString)],
    ) -> Result<Taking, String> {
        let environment = Copies::in_data(data).given().over(login);
        let synced = Synced::load(dir.harness_files())
            .map_err(|error| format!("couldn't read what was written: {error}"))?;
        let on_hosts: Vec<Harness> = on_hosts().collect();
        Ok(Taking {
            main,
            home: Home::of(&environment, &on_hosts)?,
            synced,
        })
    }

    /// Writes each of the main machine's records not written yet.
    pub fn everything(&mut self, shared: &mut Shared) {
        shared.watch.arm(&BTreeSet::new(), &BTreeSet::new());
        let main = named(&self.main, "");
        let names: Vec<String> = (shared.held.of_kind(&FILE))
            .filter(|(name, _)| name.starts_with(&main))
            .map(|(name, _)| name.to_owned())
            .collect();
        self.take_all(shared, names);
    }

    /// Writes what each record named `names` says, those of the main machine still held.
    pub fn take_all(&mut self, shared: &Shared, names: impl IntoIterator<Item = String>) {
        let main = named(&self.main, "");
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

/// What a host last wrote of each listed file, by name: where it was and what it held; a name it
/// doesn't have isn't listed. Kept in a file in the gateway's folder
/// (`GatewayDir::harness_files`).
struct Synced {
    path: PathBuf,
    names: BTreeMap<String, Was>,
    changed: bool,
}

/// What a host last wrote of a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Was {
    path: PathBuf,
    holds: Holds,
}

impl Synced {
    /// What the file at `path` says; nothing synced when there's none.
    fn load(path: PathBuf) -> io::Result<Synced> {
        let names = kept::load(&path)?;
        Ok(Synced {
            path,
            names,
            changed: false,
        })
    }

    /// What was last written of `name` at `path`; `None` for none, or for one written elsewhere.
    fn get(&self, name: &str, path: &Path) -> Option<Holds> {
        (self.names.get(name))
            .filter(|was| was.path == path)
            .map(|was| was.holds)
    }

    /// `name` was written at `path`, holding `holds`, or `None`: removed.
    fn set(&mut self, name: &str, path: &Path, holds: Option<Holds>) {
        let now = holds.map(|holds| Was {
            path: path.to_owned(),
            holds,
        });
        let was = match now.clone() {
            Some(now) => self.names.insert(name.to_owned(), now),
            None => self.names.remove(name),
        };
        self.changed |= was != now;
    }

    /// Saves what changed since the last save.
    fn save(&mut self) {
        if !self.changed {
            return;
        }
        match kept::save(&self.path, &self.names) {
            Ok(()) => self.changed = false,
            Err(error) => log::error!("couldn't save {}: {error}", self.path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_written_counts_only_where_it_was_written() {
        let mut synced = Synced {
            path: PathBuf::from("unsaved.json"),
            names: BTreeMap::new(),
            changed: false,
        };
        let holds = Holds {
            sha256: Sha256::from_bytes([1; 32]),
            executable: false,
        };
        let (old, new) = (Path::new("/h/.claude/CLAUDE.md"), Path::new("/h/c/CLAUDE.md"));
        synced.set("claude/CLAUDE.md", old, Some(holds));
        assert_eq!(synced.get("claude/CLAUDE.md", old), Some(holds));
        assert_eq!(synced.get("claude/CLAUDE.md", new), None);
    }
}
