//! What to do with a listed file, one way, from the main machine (`docs/hosts.md` 5.2). A main
//! machine records what a file holds there, its contents and whether it runs as a program, or that
//! it's gone, whenever that isn't what its own record of it says ([`recorded`]); it writes nothing
//! another device records. A host writes what its main machine's record says whenever that isn't
//! what it last wrote of it ([`Synced`], a file in the gateway's folder), so a change its copies
//! make stays until the main machine's next change of the file. What it wrote counts only at the
//! place it wrote it: once a copy's folder moves, its files there are new.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use koyo_gateway_control::{Record, Value, kept};
use serde::{Deserialize, Serialize};

use super::scan::Holds;

/// What a record says a file holds, or `None` for removed; an error for a value that isn't a
/// file's.
pub fn says(record: &Record) -> Result<Option<Holds>, String> {
    match *record.value() {
        Value::Removed => Ok(None),
        Value::Contents {
            sha256, executable, ..
        } => Ok(Some(Holds { sha256, executable })),
        Value::Bytes(_) => Err(format!(
            "{} by {} isn't a file's record",
            record.key(),
            record.device()
        )),
    }
}

/// Whether a main machine records a file that holds `here` (`None`: none here), of which its own
/// record is `own`: when there's none and the file is, or when the record says otherwise. A record
/// that isn't a file's is left as it is.
pub fn recorded(here: Option<Holds>, own: Option<&Record>) -> bool {
    match own.map(says) {
        None => here.is_some(),
        Some(Ok(said)) => said != here,
        Some(Err(_)) => false,
    }
}

/// What a host last wrote of each listed file, by name: where it was and what it held; a name it
/// doesn't have isn't listed. Kept in a file in the gateway's folder.
pub struct Synced {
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
    pub fn load(path: PathBuf) -> io::Result<Synced> {
        let names = kept::load(&path)?;
        Ok(Synced {
            path,
            names,
            changed: false,
        })
    }

    /// What was last written of `name` at `path`; `None` for none, or for one written elsewhere.
    pub fn get(&self, name: &str, path: &Path) -> Option<Holds> {
        (self.names.get(name))
            .filter(|was| was.path == path)
            .map(|was| was.holds)
    }

    /// `name` was written at `path`, holding `holds`, or `None`: removed.
    pub fn set(&mut self, name: &str, path: &Path, holds: Option<Holds>) {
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
    pub fn save(&mut self) {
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
    use koyo_gateway_control::{Key, KeyPair, Sha256};

    use super::*;

    /// What a file holds: the contents `n`, a program to run when `n` is 100 or more.
    fn holds(n: u8) -> Holds {
        Holds {
            sha256: Sha256::from_bytes([n % 100; 32]),
            executable: n >= 100,
        }
    }

    fn record(value: Option<u8>) -> Record {
        let key = Key {
            kind: "file".parse().unwrap(),
            name: "d/claude/settings.json".parse().unwrap(),
        };
        let value = value.map_or(Value::Removed, |n| Value::Contents {
            sha256: holds(n).sha256,
            size: 1,
            executable: holds(n).executable,
        });
        Record::signed(&KeyPair::from_seed(&[1; 32]).unwrap(), key, value, 9)
    }

    #[test]
    fn a_main_machine_records_a_file_whenever_its_own_record_says_otherwise() {
        let cases: [(&str, Option<u8>, Option<Record>, bool); 8] = [
            ("nothing anywhere", None, None, false),
            ("new, no record", Some(1), None, true),
            ("as recorded", Some(1), Some(record(Some(1))), false),
            ("changed", Some(2), Some(record(Some(1))), true),
            ("now a program", Some(101), Some(record(Some(1))), true),
            ("removed", None, Some(record(Some(1))), true),
            ("removal recorded", None, Some(record(None)), false),
            ("back after its removal", Some(1), Some(record(None)), true),
        ];
        for (case, here, own, records) in cases {
            assert_eq!(recorded(here.map(holds), own.as_ref()), records, "{case}");
        }
    }

    #[test]
    fn what_was_written_counts_only_where_it_was_written() {
        let mut synced = Synced {
            path: PathBuf::from("unsaved.json"),
            names: BTreeMap::new(),
            changed: false,
        };
        let (old, new) = (Path::new("/h/.claude/CLAUDE.md"), Path::new("/h/c/CLAUDE.md"));
        synced.set("claude/CLAUDE.md", old, Some(holds(1)));
        assert_eq!(synced.get("claude/CLAUDE.md", old), Some(holds(1)));
        assert_eq!(synced.get("claude/CLAUDE.md", new), None);
    }
}
