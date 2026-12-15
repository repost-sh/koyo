//! Each worktree's Editor, VS Code's server, code-server, run where the worktree is
//! (`koyo.workspace.v1.EditorService`): on this host, or in the worktree's container, one for each
//! worktree, in a folder of the service's data, `<data>/editor/<worktree>/`, where the service
//! reaches its server's socket and listens on its link's.
//!
//! A worktree's server runs while anyone follows its Editor and, for one in a container, while
//! the container runs; it ends [`IDLE_STOP`] after the last follow ends, when the container stops,
//! when the worktree is removed, or with the service. One that ended or failed starts again as a
//! follow begins. Each start has a number of its own and a secret of its own, which its pages
//! carry as code-server's cookie. A file or what changed is shown in each workbench linked
//! (`link`), or kept for the first that links; what's kept goes with the worktree's entry, once it
//! has neither followers nor a server. A browser's connection reaches the server's socket through
//! the service (`tunnel`).

mod link;
mod place;
mod server;
#[cfg(test)]
pub(crate) mod tests;
pub mod tunnel;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use koyo_daemon::editor::wire::Tell;
use koyo_workspace_control::{
    Code, ContainerState, EditorDown, EditorShow, EditorState, Failure, WorktreeId,
};
use parking_lot::Mutex;
use tokio::sync::mpsc;

use crate::service::Service;
use link::Links;
use server::Server;

/// How long a server runs on once nobody follows its Editor, so one opened again skips a cold
/// start.
pub const IDLE_STOP: Duration = Duration::from_secs(60);
/// How long a server may take to listen: one in a container waits for its login shell first.
pub const LISTENS_WITHIN: Duration = Duration::from_secs(60);

/// What the service's Editors are run from: the server's tree in the host's install, none when
/// it has none, how long a server runs on once nobody follows it, and how long it may take to
/// listen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub tree: Option<PathBuf>,
    pub idle: Duration,
    pub listens: Duration,
}

impl Install {
    /// The Editors of the install whose program is `program`, as the service runs them.
    pub fn of(program: &Path) -> Install {
        Install {
            tree: koyo_daemon::editor::tree(program),
            idle: IDLE_STOP,
            listens: LISTENS_WITHIN,
        }
    }
}

/// Where a worktree is, which is where its Editor's server runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    /// On this host, at `path`.
    Here { path: PathBuf },
    /// In the container `name`, at `path` there.
    Contained { name: String, path: PathBuf },
}

impl Where {
    /// The worktree's path where it is.
    pub fn path(&self) -> &Path {
        match self {
            Where::Here { path } | Where::Contained { path, .. } => path,
        }
    }
}

/// The host's Editors: the server's tree in the host's install, where their folders go, and each
/// worktree's entry.
pub struct Editors {
    /// The service they're the Editors of, which their servers start on threads of its.
    service: Weak<Service>,
    tree: Option<PathBuf>,
    root: PathBuf,
    entries: Mutex<HashMap<WorktreeId, Entry>>,
    next: AtomicU64,
    idle: Duration,
    within: Duration,
}

/// A worktree's Editor.
struct Entry {
    place: Where,
    followers: Vec<(u64, mpsc::Sender<EditorState>)>,
    state: EditorState,
    /// How many times its server was started.
    starts: u64,
    server: Option<Arc<Server>>,
    links: Arc<Links>,
    /// The idle stop under way, by its number: a later follow or stop makes it another's.
    idle: u64,
}

impl Editors {
    /// The Editors of `service`, run from `install`, their folders under `root`.
    pub fn new(service: Weak<Service>, install: Install, root: PathBuf) -> Editors {
        Editors {
            service,
            tree: install.tree,
            root,
            entries: Mutex::default(),
            next: AtomicU64::new(1),
            idle: install.idle,
            within: install.listens,
        }
    }

    /// The folder of the worktree `worktree`'s Editor.
    pub fn folder(&self, worktree: &WorktreeId) -> PathBuf {
        self.root.join(&worktree.0)
    }
}

impl Service {
    /// Follows the Editor of the worktree `worktree` of `project`, at `place`, for `follower`,
    /// who is told where it stands now and at each change: its server starts unless it runs or
    /// starts, once its container runs. The follower's number, by which it lets go.
    pub(crate) fn follow_editor(
        &self,
        worktree: &WorktreeId,
        (place, running): (Where, bool),
        follower: mpsc::Sender<EditorState>,
    ) -> u64 {
        let editors = &self.editors;
        let id = editors.next.fetch_add(1, Ordering::Relaxed);
        let mut entries = editors.entries.lock();
        let entry = entries.entry(worktree.clone()).or_insert_with(|| Entry::at(place));
        entry.idle += 1;
        let idle = !matches!(entry.state, EditorState::Starting { .. } | EditorState::Running { .. });
        if !idle {
            let _ = follower.try_send(entry.state.clone());
        }
        entry.followers.push((id, follower));
        if idle {
            entry.say(EditorState::Starting {
                waits_for_container: !running,
            });
            if running {
                self.start_editor(worktree, entry);
            }
        }
        id
    }

    /// Lets the follower `id` of the worktree `worktree`'s Editor go: once none follows, its
    /// server ends after the idle wait, unless a follow begins meanwhile.
    pub(crate) fn unfollow_editor(&self, worktree: &WorktreeId, id: u64) {
        let mut entries = self.editors.entries.lock();
        let Some(entry) = entries.get_mut(worktree) else {
            return;
        };
        entry.followers.retain(|(each, _)| *each != id);
        if entry.followers.is_empty() {
            self.idle_stop(worktree, entry);
        }
    }

    /// Shows `show` in each workbench of the worktree `worktree`'s Editor, at `place`, or keeps it
    /// for the first that links.
    pub(crate) fn show_in_editor(
        &self,
        worktree: &WorktreeId,
        place: Where,
        show: EditorShow,
    ) {
        let tell = match show {
            EditorShow::File { path, line, column } => Tell::Open { path, line, column },
            EditorShow::Changes => Tell::Changes {},
        };
        let mut entries = self.editors.entries.lock();
        let entry = entries.entry(worktree.clone()).or_insert_with(|| Entry::at(place));
        entry.links.tell(tell);
        if entry.followers.is_empty() && entry.server.is_none() {
            self.idle_stop(worktree, entry);
        }
    }

    /// The socket of the server of the worktree `worktree`'s Editor, while it runs.
    pub(crate) fn editor_socket(&self, worktree: &WorktreeId) -> Result<PathBuf, Failure> {
        let entries = self.editors.entries.lock();
        let runs = entries.get(worktree).is_some_and(|entry| entry.server.is_some());
        if !runs {
            let words = format!("The Editor of {worktree} doesn't run.");
            return Err(Failure::new(Code::Refused, words));
        }
        Ok(self.editors.folder(worktree).join("server.sock"))
    }

    /// The container `name` now stands at `state`: a followed Editor of its worktree starts once
    /// it runs, and one that runs ends as it stops, to start again once it runs.
    pub(crate) fn editor_container(&self, name: &str, state: &ContainerState) {
        let running = matches!(state, ContainerState::Running);
        let mut entries = self.editors.entries.lock();
        for (worktree, entry) in entries.iter_mut() {
            let ours = matches!(&entry.place, Where::Contained { name: each, .. } if each == name);
            if !ours || entry.followers.is_empty() {
                continue;
            }
            match (running, &entry.state) {
                (true, EditorState::Starting { waits_for_container: true }) => {
                    entry.say(EditorState::Starting {
                        waits_for_container: false,
                    });
                    self.start_editor(worktree, entry);
                }
                (false, EditorState::Starting { waits_for_container: false } | EditorState::Running { .. }) => {
                    entry.stop();
                    entry.say(EditorState::Starting {
                        waits_for_container: true,
                    });
                }
                _ => {}
            }
        }
    }

    /// Ends the Editor of the worktree `worktree`, which goes.
    pub(crate) fn end_editor(&self, worktree: &WorktreeId) {
        let entry = self.editors.entries.lock().remove(worktree);
        if let Some(mut entry) = entry {
            entry.stop();
        }
    }

    /// Ends every Editor, as the service stops.
    pub fn end_editors(&self) {
        let entries: Vec<Entry> = self.editors.entries.lock().drain().map(|(_, entry)| entry).collect();
        for mut entry in entries {
            entry.stop();
        }
    }

    /// Starts the server of `entry`, the worktree `worktree`'s, on a thread of its own, under the
    /// next start's number.
    fn start_editor(&self, worktree: &WorktreeId, entry: &mut Entry) {
        entry.starts += 1;
        let start = entry.starts;
        let Some(tree) = self.editors.tree.clone() else {
            entry.say(EditorState::Down(EditorDown::Missing));
            return;
        };
        let Some(service) = self.editors.service.upgrade() else {
            return;
        };
        let worktree = worktree.clone();
        let place = entry.place.clone();
        let links = Arc::clone(&entry.links);
        let started = std::thread::Builder::new()
            .name("workspace-editor".into())
            .spawn(move || {
                let dir = service.editors.folder(&worktree);
                let begun = server::start(&service, (&tree, &dir), &place, (start, links));
                service.started_editor(&worktree, start, begun);
            });
        if let Err(error) = started {
            entry.say(EditorState::Down(EditorDown::Failed(error.to_string())));
        }
    }

    /// The start `start` of the worktree `worktree`'s server came to `begun`: it runs, unless
    /// a later start or a stop came first, or it didn't start.
    fn started_editor(
        &self,
        worktree: &WorktreeId,
        start: u64,
        begun: Result<(Server, String), String>,
    ) {
        let mut entries = self.editors.entries.lock();
        let current = entries.get_mut(worktree).filter(|entry| entry.starts == start);
        let (entry, (server, secret)) = match (current, begun) {
            (Some(entry), Ok(begun)) => (entry, begun),
            (Some(entry), Err(why)) => {
                entry.say(EditorState::Down(EditorDown::Failed(why)));
                return;
            }
            (None, Ok((server, _))) => {
                server.stop();
                return;
            }
            (None, Err(_)) => return,
        };
        let server = Arc::new(server);
        entry.server = Some(Arc::clone(&server));
        entry.say(EditorState::Running { start, secret });
        let Some(service) = self.editors.service.upgrade() else {
            return;
        };
        let worktree = worktree.clone();
        let watched = std::thread::Builder::new()
            .name("workspace-editor-wait".into())
            .spawn(move || {
                server.wait();
                service.ended_editor(&worktree, start);
            });
        if let Err(error) = watched {
            log::warn!("couldn't watch the Editor's server: {error}");
        }
    }

    /// The start `start` of the worktree `worktree`'s server ended, unless it was stopped: its
    /// followers are told.
    fn ended_editor(&self, worktree: &WorktreeId, start: u64) {
        let mut entries = self.editors.entries.lock();
        let Some(entry) = entries.get_mut(worktree) else {
            return;
        };
        if entry.starts != start || entry.server.is_none() {
            return;
        }
        entry.server = None;
        entry.links.close();
        entry.say(EditorState::Down(EditorDown::Ended));
    }

    /// Ends the worktree `worktree`'s server, and its entry with what it kept, after the idle
    /// wait, unless a follow or another stop comes first.
    fn idle_stop(&self, worktree: &WorktreeId, entry: &mut Entry) {
        entry.idle += 1;
        let idle = entry.idle;
        let Some(service) = self.editors.service.upgrade() else {
            return;
        };
        let worktree = worktree.clone();
        let wait = self.editors.idle;
        let scheduled = std::thread::Builder::new()
            .name("workspace-editor-idle".into())
            .spawn(move || {
                let asked = std::time::Instant::now();
                while asked.elapsed() < wait {
                    std::thread::park_timeout(wait.saturating_sub(asked.elapsed()));
                }
                let mut entries = service.editors.entries.lock();
                let due = entries
                    .get(&worktree)
                    .is_some_and(|entry| entry.idle == idle && entry.followers.is_empty());
                if due && let Some(mut entry) = entries.remove(&worktree) {
                    drop(entries);
                    entry.stop();
                }
            });
        if let Err(error) = scheduled {
            log::warn!("couldn't schedule the Editor's stop: {error}");
        }
    }
}

impl Entry {
    /// A worktree's Editor at `place`, which nobody follows yet.
    fn at(place: Where) -> Entry {
        let links = Arc::new(Links::new(place.path().to_owned()));
        Entry {
            place,
            followers: Vec::new(),
            state: EditorState::Down(EditorDown::Ended),
            starts: 0,
            server: None,
            links,
            idle: 0,
        }
    }

    /// It stands at `state` from now on: every follower is told.
    fn say(&mut self, state: EditorState) {
        self.followers.retain(|(_, follower)| follower.try_send(state.clone()).is_ok());
        self.state = state;
    }

    /// Ends its server, if one runs or starts, and its links: a start under way is let go.
    fn stop(&mut self) {
        self.starts += 1;
        self.links.close();
        if let Some(server) = self.server.take() {
            let stopping = std::thread::Builder::new()
                .name("workspace-editor-stop".into())
                .spawn(move || server.stop());
            if let Err(error) = stopping {
                log::warn!("couldn't stop the Editor's server: {error}");
            }
        }
    }
}
