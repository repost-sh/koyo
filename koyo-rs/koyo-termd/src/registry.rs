//! Every terminal the daemon has, and the file that remembers them across a restart so the
//! app and agents can offer to run them again.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use koyo_term_control::{CliChat, Control, Exit, Handle, Status, TerminalRecord, WorktreeRef};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::host::{Host, runs_in};

/// The registry's format: 2 since a status word this build doesn't know is refused, and a
/// process's terminal says which process it runs. A file of format 1 is read as it was written
/// (`from_format_1`).
const FORMAT: u32 = 2;

#[derive(Serialize)]
struct Stored {
    format: u32,
    terminals: Vec<TerminalRecord>,
}

/// A registry file as read, its rows as its format wrote them.
#[derive(Deserialize)]
struct Read {
    format: u32,
    terminals: Vec<Value>,
}

/// A row of format 1, as format 2 has it. Its status is the one every terminal loaded gets,
/// ended, as it may be a word since retired. A terminal Koyo itself opened (made by `system`),
/// before terminals said what process they run, ran a process of its worktree's
/// `.koyo/koyo.yml`, opened by the name the file gives it, which it kept: it's that process's
/// terminal.
fn from_format_1(mut row: Value) -> Value {
    let Some(fields) = row.as_object_mut() else {
        return row;
    };
    fields.insert("status".into(), Value::from("exited"));
    let by_koyo = (fields.get("created_by").and_then(|by| by.get("kind")))
        .is_some_and(|kind| kind == "system");
    let named = fields
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if by_koyo
        && !fields.contains_key("process")
        && let Some(name) = named
    {
        fields.insert("process".into(), Value::from(name));
    }
    row
}

pub struct Registry {
    path: PathBuf,
    terminals: BTreeMap<Handle, TerminalRecord>,
    dirty: bool,
}

impl Registry {
    /// Reads the file, marking every terminal in it as ended by the restart, as of none of this
    /// daemon's versions, which count from its start: one whose program
    /// the daemon's stop ended says so already, and one with no end recorded ran when its
    /// daemon died, so the daemon restarted under it. A record older than the folder it runs in
    /// is given its worktree's, or the folder it was last in, and one older than what it runs
    /// what its command runs on `host` (`Host::ran`). A file of format 1 is read as format 2
    /// has it (`from_format_1`). A missing file is an empty registry, an unreadable one is set
    /// aside and logged.
    pub fn load(path: PathBuf, host: &Host) -> Registry {
        let mut registry = Registry {
            path,
            terminals: BTreeMap::new(),
            dirty: false,
        };
        let text = match std::fs::read_to_string(&registry.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return registry,
            Err(error) => {
                log::warn!("starting without {}: {error}", registry.path.display());
                return registry;
            }
        };
        let read = serde_json::from_str::<Read>(&text).and_then(|read| {
            let rows = (read.terminals.into_iter()).map(|row| {
                if read.format == 1 {
                    from_format_1(row)
                } else {
                    row
                }
            });
            let records = rows
                .map(serde_json::from_value::<TerminalRecord>)
                .collect::<Result<Vec<_>, _>>()?;
            Ok((read.format, records))
        });
        match read {
            Ok((format, terminals)) if format <= FORMAT => {
                for mut record in terminals {
                    record.pid = None;
                    record.status = Status::Exited;
                    record.attached_clients = 0;
                    record.control = Control::default();
                    record.pinned = None;
                    record.version = 0;
                    if record.runs_in.as_os_str().is_empty() {
                        record.runs_in = runs_in(record.worktree.as_ref(), &record.cwd);
                    }
                    if record.runs.is_empty() {
                        record.runs = host.ran(&record);
                    }
                    if record.exit.is_none() {
                        record.exit = Some(Exit::now(None, None, true));
                        record.status_reason = "the daemon restarted under it".into();
                    }
                    registry.terminals.insert(record.handle.clone(), record);
                }
            }
            Ok((format, _)) => log::warn!(
                "ignoring {}: format {format} is past {FORMAT}",
                registry.path.display(),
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

    /// The terminals of `worktree` (`None` for those outside any checkout).
    fn of_worktree(&self, worktree: Option<&Path>) -> impl Iterator<Item = &TerminalRecord> {
        self.terminals.values().filter(move |record| {
            record.worktree.as_ref().map(|worktree| worktree.path.as_path())
                == worktree
        })
    }

    /// `chat`'s terminal in `worktree`: the one that runs it.
    pub fn of_chat(&self, worktree: Option<&Path>, chat: &CliChat) -> Option<&TerminalRecord> {
        (self.of_worktree(worktree)).find(|record| record.chat.as_ref() == Some(chat))
    }

    /// The terminal of `worktree` that runs its process `process`.
    pub fn of_process(&self, worktree: Option<&Path>, process: &str) -> Option<&TerminalRecord> {
        (self.of_worktree(worktree)).find(|record| record.process.as_deref() == Some(process))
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

    /// The distinct worktrees with terminals, for resolving selectors against.
    pub fn known_worktrees(&self) -> Vec<WorktreeRef> {
        let mut found: BTreeMap<&Path, &WorktreeRef> = BTreeMap::new();
        for worktree in self.terminals.values().filter_map(|record| record.worktree.as_ref())
        {
            found.entry(&worktree.path).or_insert(worktree);
        }
        found.into_values().cloned().collect()
    }

    pub fn list(&self, worktree: Option<&Path>) -> Vec<TerminalRecord> {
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
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use koyo_term_control::{Account, Actor, Size};

    use super::*;
    use crate::host::tests::host;

    /// A terminal of `worktree`, on `branch`, its login shell running.
    pub(crate) fn record(branch: &str, worktree: &str) -> TerminalRecord {
        TerminalRecord {
            handle: Handle::generate(),
            worktree: Some(WorktreeRef {
                path: worktree.into(),
                repo_main: "/w/main".into(),
                branch: Some(branch.into()),
            }),
            title: None,
            cwd: worktree.into(),
            runs_in: worktree.into(),
            command: vec![],
            env: BTreeMap::new(),
            account: Account::InUse,
            size: Size::default(),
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
            runs: "zsh".into(),
            process: None,
            close_after_exit: koyo_term_control::CloseAfterExit::Never,
            version: 0,
        }
    }

    #[test]
    fn persists_and_reloads_as_ended_by_the_restart() {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-termd/registry");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("registry.json");
        let host = host("/bin/zsh");
        let mut registry = Registry::load(path.clone(), &host);
        let a = TerminalRecord {
            version: 7,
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
        assert_eq!(registry.known_worktrees().len(), 2);
        assert_eq!(registry.list(Some(Path::new("/w/feat-c"))).len(), 1);
        let feat_a = Some(Path::new("/w/feat-a"));
        assert_eq!(
            registry.of_chat(feat_a, &chat).map(|r| &r.handle),
            Some(&b.handle)
        );
        assert_eq!(registry.of_chat(Some(Path::new("/w/feat-c")), &chat), None);
        registry.persist().unwrap();

        let reloaded = Registry::load(path, &host);
        assert_eq!(reloaded.iter().count(), 3);
        let a_again = reloaded.get(&a.handle).unwrap();
        assert_eq!(a_again.status, Status::Exited);
        assert_eq!(a_again.pid, None);
        assert!(a_again.exit.is_some_and(|exit| exit.daemon_restart && exit.ended_ms.is_some()));
        assert_eq!(a_again.attached_clients, 0);
        assert_eq!(a_again.pinned, None);
        assert_eq!(a_again.version, 0, "as of none of the next daemon's versions");
        assert_eq!(a_again.chat, None);
        assert_eq!(reloaded.get(&b.handle).unwrap().chat, Some(chat));
    }

    /// A record of format 1, kept before pins, chats, the folder a terminal runs in, what it runs
    /// and the process it runs existed, reads: a status since retired with it, given the folder of
    /// its worktree, or of no worktree the folder it was last in, and what its command runs, a
    /// line by the line alone. One Koyo itself opened ran the process it was named after, and is
    /// that process's, so opening the process again finds it rather than running it twice.
    #[test]
    fn a_record_of_format_1_still_reads_a_process_koyo_opened_its_own() {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-termd/older");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let person = Actor {
            kind: koyo_term_control::ActorKind::Human,
            id: "human".into(),
            label: "you".into(),
        };
        let of_worktree = TerminalRecord {
            cwd: "/elsewhere".into(),
            created_by: person.clone(),
            ..record("old", "/w/feat-a")
        };
        let of_none = TerminalRecord {
            worktree: None,
            cwd: "/home/me".into(),
            command: vec!["make".into(), "test".into()],
            created_by: person,
            ..record("none", "/w/feat-a")
        };
        let web = TerminalRecord {
            command: vec!["/bin/zsh".into(), "-lc".into(), "pnpm dev".into()],
            ..record("web", "/w/feat-a")
        };
        let older =
            [(&of_worktree, "zsh-2"), (&of_none, "make"), (&web, "web")].map(|(record, name)| {
                let mut kept = serde_json::to_value(record).unwrap();
                let kept_fields = kept.as_object_mut().unwrap();
                for field in ["pinned", "chat", "runs_in", "runs", "process", "close_after_exit"] {
                    kept_fields.remove(field);
                }
                kept_fields.insert("status".into(), "idle".into());
                kept_fields.insert("name".into(), name.into());
                kept
            });
        let stored = serde_json::json!({ "format": 1, "terminals": older });
        std::fs::write(dir.join("registry.json"), stored.to_string()).unwrap();
        let registry = Registry::load(dir.join("registry.json"), &host("/bin/zsh"));
        let read = |record: &TerminalRecord| registry.get(&record.handle).unwrap().clone();
        let (of_worktree, of_none, web) = (read(&of_worktree), read(&of_none), read(&web));
        assert_eq!((of_worktree.pinned, of_worktree.chat), (None, None));
        assert_eq!(of_worktree.runs_in, PathBuf::from("/w/feat-a"));
        assert_eq!(of_none.runs_in, PathBuf::from("/home/me"));
        assert_eq!((of_worktree.runs.as_str(), of_none.runs.as_str()), ("zsh", "make test"));
        assert_eq!(of_worktree.status, Status::Exited);
        assert_eq!((web.process.as_deref(), web.runs.as_str()), (Some("web"), "pnpm dev"));
        assert_eq!((of_worktree.process, of_none.process), (None, None), "Koyo opened neither");
        let feat_a = Some(Path::new("/w/feat-a"));
        assert_eq!(
            registry
                .of_process(feat_a, "web")
                .map(|found| &found.handle),
            Some(&web.handle)
        );
    }
}
