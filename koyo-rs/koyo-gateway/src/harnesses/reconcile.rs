//! What to do with a listed file, from three things: what it holds here, its contents and
//! whether it runs as a program, what this device last synced of it, and the pool's record of
//! it. What this device last synced (`Synced`, a file in the gateway's folder) tells a change
//! made here from one made in the pool since: a file it had and no longer has was removed here,
//! and a file it never had is the pool's to give. What it synced counts only at the place it
//! synced it: once a harness's folder moves, as when `CLAUDE_CONFIG_DIR` is set, its files there
//! are new to this device, not removed from the old place.
//!
//! - Here and the pool agree: nothing, but noting that they do.
//! - Nothing changed here since the last sync: the pool's record is written here.
//! - Something changed here, and the pool didn't since the last sync, or has no record: it is
//!   recorded.
//! - Both changed, or a file here the pool says otherwise of that this device never synced (a
//!   device back from away, or newly joined): the later wins, the file's modification time
//!   against the record's time. A removal here is recorded, as a removal has no time.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use koyo_gateway_control::{Record, Value, kept};
use serde::{Deserialize, Serialize};

use super::scan::{Holds, Local};

/// What to do with a listed file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Here and the pool agree on what it holds, which this device notes as synced.
    Agreed(Option<Holds>),
    /// Record what it holds here, or that it's gone.
    Record,
    /// Write here what the pool's record says.
    Take,
}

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

/// What to do with a file that is `local` here (`None`: none here), of which this device last
/// synced `synced`, and of which the pool holds `record`.
pub fn decide(local: Option<&Local>, synced: Option<Holds>, record: Option<&Record>) -> Step {
    let here = local.map(|local| local.holds);
    let Some(record) = record else {
        return if here == synced {
            Step::Nothing
        } else {
            Step::Record
        };
    };
    let Ok(pool) = says(record) else {
        return Step::Nothing;
    };
    if pool == here {
        return if synced == here {
            Step::Nothing
        } else {
            Step::Agreed(here)
        };
    }
    if here == synced {
        return Step::Take;
    }
    if synced.is_some() && pool == synced {
        return Step::Record;
    }
    match local {
        Some(local) if local.modified <= record.at() => Step::Take,
        _ => Step::Record,
    }
}

/// What this device last synced of each listed file, by name: where it was and what it held,
/// as it recorded it or wrote it; a name it doesn't have isn't listed. Kept in a file in the
/// gateway's folder.
pub struct Synced {
    path: PathBuf,
    names: BTreeMap<String, Was>,
    changed: bool,
}

/// What this device last synced of a file.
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

    /// What this device last synced of `name` at `path`; `None` for none, or for one it synced
    /// elsewhere.
    pub fn get(&self, name: &str, path: &Path) -> Option<Holds> {
        (self.names.get(name))
            .filter(|was| was.path == path)
            .map(|was| was.holds)
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.names.keys()
    }

    /// This device has `name` at `path` in step with the pool, holding `holds`, or `None`: it
    /// has none.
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

    fn local(n: u8, modified: u64) -> Local {
        Local {
            holds: holds(n),
            modified,
        }
    }

    fn agreed(n: u8) -> Step {
        Step::Agreed(Some(holds(n)))
    }

    fn record(value: Option<u8>, at: u64) -> Record {
        let key = Key {
            kind: "file".parse().unwrap(),
            name: "claude/settings.json".parse().unwrap(),
        };
        let value = value.map_or(Value::Removed, |n| Value::Contents {
            sha256: holds(n).sha256,
            size: 1,
            executable: holds(n).executable,
        });
        Record::signed(&KeyPair::from_seed(&[1; 32]).unwrap(), key, value, at)
    }

    /// A case: what it is, the file here, the last sync's contents, the pool's record, the step.
    type Case = (&'static str, Option<Local>, Option<u8>, Option<Record>, Step);

    #[test]
    fn here_and_the_pool_and_the_last_sync_decide_the_step() {
        let cases: [Case; 15] = [
            ("nothing anywhere", None, None, None, Step::Nothing),
            ("new here, no record", Some(local(1, 5)), None, None, Step::Record),
            ("removed here, no record", None, Some(1), None, Step::Record),
            ("unchanged, no record", Some(local(1, 5)), Some(1), None, Step::Nothing),
            ("in step", Some(local(1, 5)), Some(1), Some(record(Some(1), 9)), Step::Nothing),
            ("agree, not noted", Some(local(2, 5)), Some(1), Some(record(Some(2), 9)), agreed(2)),
            ("both removed", None, Some(1), Some(record(None, 9)), Step::Agreed(None)),
            ("never had it", None, None, Some(record(Some(1), 9)), Step::Take),
            ("changed there", Some(local(1, 5)), Some(1), Some(record(Some(2), 9)), Step::Take),
            ("changed here", Some(local(2, 5)), Some(1), Some(record(Some(1), 9)), Step::Record),
            ("here later", Some(local(2, 10)), Some(1), Some(record(Some(3), 9)), Step::Record),
            ("there later", Some(local(2, 9)), Some(1), Some(record(Some(3), 9)), Step::Take),
            ("removed here, changed there", None, Some(1), Some(record(Some(3), 9)), Step::Record),
            ("now a program", Some(local(101, 5)), Some(1), Some(record(Some(1), 9)), Step::Record),
            ("a program there", Some(local(1, 5)), Some(1), Some(record(Some(101), 9)), Step::Take),
        ];
        for (case, here, synced, pool, step) in cases {
            assert_eq!(decide(here.as_ref(), synced.map(holds), pool.as_ref()), step, "{case}");
        }
        let joined = Some(record(None, 9));
        assert_eq!(decide(Some(&local(2, 10)), None, joined.as_ref()), Step::Record);
        assert_eq!(decide(Some(&local(2, 8)), None, joined.as_ref()), Step::Take);
    }

    #[test]
    fn what_was_synced_counts_only_where_it_was_synced() {
        let mut synced = Synced {
            path: PathBuf::from("unsaved.json"),
            names: BTreeMap::new(),
            changed: false,
        };
        let (old, new) = (Path::new("/h/.claude/CLAUDE.md"), Path::new("/h/c/CLAUDE.md"));
        synced.set("claude/CLAUDE.md", old, Some(holds(1)));
        assert_eq!(synced.get("claude/CLAUDE.md", old), Some(holds(1)));
        assert_eq!(synced.get("claude/CLAUDE.md", new), None);
        let moved = decide(None, synced.get("claude/CLAUDE.md", new), None);
        assert_eq!(moved, Step::Nothing, "a file synced elsewhere was taken as removed here");
    }
}
