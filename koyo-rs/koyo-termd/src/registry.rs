//! Every terminal the daemon has, and the file that remembers them across a restart so the
//! app and agents can offer to run them again. `docs/terminals.md` 5.2 and 5.9.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use koyo_term_control::{
    CliChat, Control, Exit, Handle, Status, TerminalRecord, WorktreeRef, WorktreeSummary,
};
use serde::{Deserialize, Serialize};

use crate::host::runs_in;

const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Stored {
    format: u32,
    terminals: Vec<TerminalRecord>,
}

pub struct Registry {
    path: PathBuf,
    terminals: BTreeMap<Handle, TerminalRecord>,
    dirty: bool,
    /// The names, by worktree, given to terminals still starting, which no other terminal
    /// may be given meanwhile.
    opening: BTreeSet<(Option<PathBuf>, String)>,
}

impl Registry {
    /// Reads the file, marking every terminal in it as ended by the restart: one whose program
    /// the daemon's stop ended says so already, and one with no end recorded ran when its
    /// daemon died, so the daemon restarted under it. A record older than the folder it runs in
    /// is given its worktree's, or the folder it was last in. A missing file is an empty
    /// registry, an unreadable one is set aside and logged.
    pub fn load(path: PathBuf) -> Registry {
        let mut registry = Registry {
            path,
            terminals: BTreeMap::new(),
            dirty: false,
            opening: BTreeSet::new(),
        };
        let text = match std::fs::read_to_string(&registry.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return registry,
            Err(error) => {
                log::warn!("starting without {}: {error}", registry.path.display());
                return registry;
            }
        };
        match serde_json::from_str::<Stored>(&text) {
            Ok(stored) if stored.format == FORMAT => {
                for mut record in stored.terminals {
                    record.pid = None;
                    record.status = Status::Exited;
                    record.attached_clients = 0;
                    record.control = Control::default();
                    record.pinned = None;
                    if record.runs_in.as_os_str().is_empty() {
                        record.runs_in = runs_in(record.worktree.as_ref(), &record.cwd);
                    }
                    if record.exit.is_none() {
                        record.exit = Some(Exit {
                            code: None,
                            signal: None,
                            daemon_restart: true,
                        });
                        record.status_reason = "the daemon restarted under it".into();
                    }
                    registry.terminals.insert(record.handle.clone(), record);
                }
            }
            Ok(stored) => log::warn!(
                "ignoring {}: format {} isn't {FORMAT}",
                registry.path.display(),
                stored.format
            ),
            Err(error) => {
                let aside = registry.path.with_extension("json.unreadable");
                log::warn!(
                    "setting {} aside as {}: {error}",
                    registry.path.display(),
                    aside.display()
                );
                let _ = std::fs::rename(&registry.path, aside);
            }
        }
        registry
    }

    pub fn get(&self, handle: &Handle) -> Option<&TerminalRecord> {
        self.terminals.get(handle)
    }

    pub fn iter(&self) -> impl Iterator<Item = &TerminalRecord> {
        self.terminals.values()
    }

    /// The terminal called `name` in `worktree` (`None` for the group outside any checkout).
    pub fn by_name(&self, worktree: Option<&Path>, name: &str) -> Option<&TerminalRecord> {
        self.terminals.values().find(|record| {
            record.name == name
                && record
                    .worktree
                    .as_ref()
                    .map(|worktree| worktree.path.as_path())
                    == worktree
        })
    }

    /// `chat`'s terminal in `worktree`: the one called `name` that runs `chat`. One called so
    /// that runs anything else, as another client may have named one, is never the chat's.
    pub fn of_chat(
        &self,
        worktree: Option<&Path>,
        name: &str,
        chat: &CliChat,
    ) -> Option<&TerminalRecord> {
        (self.by_name(worktree, name)).filter(|record| record.chat.as_ref() == Some(chat))
    }

    /// The first of `base`, `base-2`, `base-3` and on that no terminal of `worktree` has or
    /// is being given, held for the terminal being opened until it's `put` or let go.
    pub fn hold_free_name(&mut self, worktree: Option<&Path>, base: &str) -> String {
        let place = worktree.map(Path::to_path_buf);
        let taken: BTreeSet<String> = (self.terminals.values())
            .filter(|record| {
                record.worktree.as_ref().map(|worktree| &worktree.path) == place.as_ref()
            })
            .map(|record| record.name.clone())
            .chain(
                (self.opening.iter())
                    .filter(|(held, _)| *held == place)
                    .map(|(_, name)| name.clone()),
            )
            .collect();
        let name = crate::host::free_name(base, &taken);
        self.opening.insert((place, name.clone()));
        name
    }

    /// Lets go of a name held for a terminal, once it's stored or didn't start.
    pub fn let_go(&mut self, worktree: Option<&Path>, name: &str) {
        (self.opening).remove(&(worktree.map(Path::to_path_buf), name.to_owned()));
    }

    /// Stores a record, new or changed, to be written out at the next `persist`.
    pub fn put(&mut self, record: TerminalRecord) {
        self.terminals.insert(record.handle.clone(), record);
        self.dirty = true;
    }

    pub fn remove(&mut self, handle: &Handle) -> Option<TerminalRecord> {
        let removed = self.terminals.remove(handle);
        self.dirty |= removed.is_some();
        removed
    }

    /// The worktrees with terminals that are `seen`, each with how many and how many want a
    /// person.
    pub fn worktrees(&self, seen: impl Fn(&TerminalRecord) -> bool) -> Vec<WorktreeSummary> {
        let mut found: BTreeMap<&Path, WorktreeSummary> = BTreeMap::new();
        for record in self.terminals.values().filter(|record| seen(record)) {
            let Some(worktree) = &record.worktree else {
                continue;
            };
            let summary = found
                .entry(&worktree.path)
                .or_insert_with(|| WorktreeSummary {
                    worktree: worktree.clone(),
                    terminals: 0,
                    needs_input: 0,
                });
            summary.terminals += 1;
            summary.needs_input += u32::from(record.status == Status::NeedsInput);
        }
        found.into_values().collect()
    }

    /// The distinct worktrees, for resolving selectors against.
    pub fn known_worktrees(&self) -> Vec<WorktreeRef> {
        self.worktrees(|_| true)
            .into_iter()
            .map(|summary| summary.worktree)
            .collect()
    }

    pub fn list(&self, worktree: Option<&Path>, status: Option<&[Status]>) -> Vec<TerminalRecord> {
        self.terminals
            .values()
            .filter(|record| {
                worktree.is_none_or(|path| {
                    record
                        .worktree
                        .as_ref()
                        .is_some_and(|worktree| worktree.path == path)
                })
            })
            .filter(|record| status.is_none_or(|wanted| wanted.contains(&record.status)))
            .cloned()
            .collect()
    }

    /// Writes the file whole, through a temporary beside it, when anything changed.
    pub fn persist(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let stored = Stored {
            format: FORMAT,
            terminals: self.terminals.values().cloned().collect(),
        };
        let text = serde_json::to_string_pretty(&stored).map_err(io::Error::other)?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, text)?;
        std::fs::rename(&temp, &self.path)?;
        self.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use koyo_term_control::{Account, Actor, NameFrom, Size};

    use super::*;

    fn record(name: &str, worktree: &str) -> TerminalRecord {
        TerminalRecord {
            held: false,
            handle: Handle::generate(),
            worktree: Some(WorktreeRef {
                path: worktree.into(),
                repo_main: "/w/main".into(),
                branch: Some(name.into()),
            }),
            name: name.into(),
            title: None,
            cwd: worktree.into(),
            runs_in: worktree.into(),
            command: vec![],
            env: BTreeMap::new(),
            account: Account::InUse,
            size: Size::default(),
            labels: BTreeSet::new(),
            created_ms: 1,
            created_by: Actor::system(),
            incarnation: 1,
            pid: Some(42),
            exit: None,
            status: Status::NeedsInput,
            status_reason: "bell".into(),
            last_exit: None,
            progress: None,
            control: Control::default(),
            attached_clients: 1,
            last_output_ms: 1,
            pinned: None,
            chat: None,
            name_from: NameFrom::Given,
        }
    }

    #[test]
    fn persists_and_reloads_as_ended_by_the_restart() {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-termd/registry");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("registry.json");
        let mut registry = Registry::load(path.clone());
        let a = TerminalRecord {
            pinned: Some(koyo_term_control::Pinned {
                cols: 120,
                rows: 40,
                by: Actor::system(),
            }),
            ..record("a", "/w/feat-a")
        };
        let chat = CliChat {
            provider: "claude".into(),
            id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
        };
        let b = TerminalRecord {
            chat: Some(chat.clone()),
            ..record("b", "/w/feat-a")
        };
        registry.put(a.clone());
        registry.put(b.clone());
        registry.put(record("c", "/w/feat-c"));
        assert_eq!(registry.worktrees(|_| true).len(), 2);
        assert_eq!(registry.worktrees(|_| true)[0].terminals, 2);
        assert_eq!(registry.list(Some(Path::new("/w/feat-c")), None).len(), 1);
        assert_eq!(
            registry
                .by_name(Some(Path::new("/w/feat-a")), "a")
                .map(|r| &r.handle),
            Some(&a.handle)
        );
        registry.persist().unwrap();

        let reloaded = Registry::load(path);
        assert_eq!(reloaded.iter().count(), 3);
        let a_again = reloaded.get(&a.handle).unwrap();
        assert_eq!(a_again.status, Status::Exited);
        assert_eq!(a_again.pid, None);
        assert!(a_again.exit.is_some_and(|exit| exit.daemon_restart));
        assert_eq!(a_again.attached_clients, 0);
        assert_eq!(a_again.pinned, None);
        assert_eq!(a_again.chat, None);
        assert_eq!(reloaded.get(&b.handle).unwrap().chat, Some(chat));
    }

    /// A record kept before pins, chats and the folder a terminal runs in existed reads, and is
    /// given the folder of its worktree, or of no worktree the folder it was last in.
    #[test]
    fn a_record_kept_before_pins_chats_and_its_place_existed_still_reads() {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-termd/older");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let of_worktree = TerminalRecord {
            cwd: "/elsewhere".into(),
            ..record("old", "/w/feat-a")
        };
        let of_none = TerminalRecord {
            worktree: None,
            cwd: "/home/me".into(),
            ..record("none", "/w/feat-a")
        };
        let older = [&of_worktree, &of_none].map(|record| {
            let mut kept = serde_json::to_value(record).unwrap();
            for field in ["pinned", "chat", "runs_in"] {
                kept.as_object_mut().unwrap().remove(field);
            }
            kept
        });
        let stored = serde_json::json!({ "format": FORMAT, "terminals": older });
        std::fs::write(dir.join("registry.json"), stored.to_string()).unwrap();
        let registry = Registry::load(dir.join("registry.json"));
        let read = |record: &TerminalRecord| registry.get(&record.handle).unwrap().clone();
        let (of_worktree, of_none) = (read(&of_worktree), read(&of_none));
        assert_eq!((of_worktree.pinned, of_worktree.chat), (None, None));
        assert_eq!(of_worktree.runs_in, PathBuf::from("/w/feat-a"));
        assert_eq!(of_none.runs_in, PathBuf::from("/home/me"));
    }
}
