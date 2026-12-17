//! The lists a phone shows, followed once asked for (`docs/remote.md` D13, one shared list per
//! host): the pool's projects as one list (`projects`), each followed host's with the worktrees of
//! every one, as the workspace service says a project was added or removed or a project's worktrees
//! changed; a host's threads, watched as the agent host says each one changed or went; and its
//! terminals (`terminals`). Each is handed on whole
//! as it changes (`Update::Projects`, `Update::Threads`, `Update::Terminals`), and asked for again
//! when the host's connection, which carried it, is back, so a list on screen is what its hosts
//! list now. A host that can't be reached keeps what it listed last; one removed takes it along.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded, select};
use koyo_chat_api::ids::ThreadId;
use koyo_chat_api::model::ThreadSummary;
use koyo_pool_api::DeviceId;
use koyo_workspace_api::{self as workspace, Followed, Project, WorktreeId};
use parking_lot::Mutex;

use crate::error::PhoneError;
use crate::host::LONGEST_WAIT;
use crate::projects::Held;
use crate::services::Services;
use crate::shared::Shared;
use crate::update::{ListedThread, Update};
use crate::{chats, follows};

pub mod terminals;

/// A host's retry cancellation pair: dropping its sender disconnects every cloned receiver.
type WakeChannel = (Sender<()>, Receiver<()>);

/// What's followed of each host.
#[derive(Default)]
pub struct Lists {
    /// What each host whose projects are followed last listed of them.
    projects: Mutex<Held>,
    /// The hosts whose threads are watched, each with its list as last told.
    threads: Mutex<HashMap<DeviceId, Vec<ListedThread>>>,
    /// What each host last said of its terminals.
    terminals: terminals::Terminals,
    /// Per-host cancellation channel for in-flight workspace/chat retry loops, dropped on resume
    /// or host removal so superseded loops exit immediately.
    wakes: Mutex<HashMap<DeviceId, WakeChannel>>,
}

impl Lists {
    /// Returns the cancellation receiver for `host`, closed when `host` reconnects or is forgotten.
    fn watch_wake(&self, host: DeviceId) -> Receiver<()> {
        self.wakes
            .lock()
            .entry(host)
            .or_insert_with(|| bounded(0))
            .1
            .clone()
    }

    /// Cancels every retry loop waiting on `host` by dropping its sender.
    fn wake(&self, host: &DeviceId) {
        self.wakes.lock().remove(host);
    }
}

/// Forgets what's followed of `host`: it was removed, and its projects leave the list.
pub fn forget(shared: &Shared, host: &DeviceId) {
    shared.lists.threads.lock().remove(host);
    shared.lists.terminals.forget(host);
    let mut projects = shared.lists.projects.lock();
    if projects.forget(host) {
        shared.feed.update(Update::Projects(projects.list()));
    }
    drop(projects);
    shared.lists.wake(host);
}

/// Follows `host`'s projects and the worktrees of each from now on, and hands the pool's list on
/// as each is taken in. What `host` says unasked meanwhile is taken in too, and beats what its
/// calls answer (`projects`).
pub fn projects(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let asked = shared.lists.projects.lock().follow(host);
    let projects = shared.answer(host, services.workspace.follow_projects())?;
    let folders = projects
        .iter()
        .map(|project| project.path.clone())
        .collect();
    let asked_worktrees = {
        let mut held = shared.lists.projects.lock();
        held.answered(host, projects, asked);
        shared.feed.update(Update::Projects(held.list()));
        held.asked()
    };
    follow_worktrees(shared, host, &services, folders, asked_worktrees)
}

/// Follows `host`'s projects and the worktrees of each from now on, as [`projects`] does, unless
/// they're followed already: every change to them then comes as it is.
pub fn follow(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    if shared.lists.projects.lock().follows(&host) {
        return Ok(());
    }
    projects(shared, host)
}

/// Follows `host`'s projects again and hands the list on, retrying with backoff while `host`'s
/// connection is up if the workspace daemon is restarting. Stops once all projects and worktrees
/// are followed, `host` disconnects (handled by [`resume`]), `host` is forgotten, or the phone
/// stops.
pub fn relist_projects(shared: &Arc<Shared>, host: DeviceId) {
    retry_while_connected(shared, host, || {
        if !shared.lists.projects.lock().follows(&host) {
            return true;
        }
        match projects(shared, host) {
            Ok(()) => true,
            Err(error) => {
                log::debug!("couldn't follow {host}'s projects again: {error}");
                false
            }
        }
    });
}

/// `host` lists `projects` now, one added or removed there: the list is handed on, and again
/// once each new one's worktrees are followed.
pub fn projects_changed(shared: &Arc<Shared>, host: DeviceId, projects: Vec<Project>) {
    let (new, asked) = {
        let mut held = shared.lists.projects.lock();
        let Some(new) = held.told(host, projects) else {
            return;
        };
        shared.feed.update(Update::Projects(held.list()));
        (new, held.asked())
    };
    if new.is_empty() {
        return;
    }
    let Ok(services) = shared.services(host) else {
        return;
    };
    if follow_worktrees(shared, host, &services, new, asked).is_err() {
        relist_projects(shared, host);
    }
}

/// The worktree `id` of `project` on `host`, as `host` last listed it, if it did.
pub fn worktree(
    shared: &Shared,
    host: DeviceId,
    project: &Path,
    id: &WorktreeId,
) -> Option<workspace::Worktree> {
    shared.lists.projects.lock().worktree(host, project, id).cloned()
}

/// The hosts that hold the project of the worktree `id` among their projects, in the order of
/// their keys, as the hosts followed listed them.
pub fn holders(shared: &Shared, id: &WorktreeId) -> Vec<DeviceId> {
    shared.lists.projects.lock().holders(id)
}

/// The id of the worktree at `path` on `host`, as last listed.
pub fn worktree_id(shared: &Shared, host: DeviceId, path: &Path) -> Option<WorktreeId> {
    shared.lists.projects.lock().worktree_id(host, path)
}

/// The main checkout of the project of the worktree `id` on `host`, as last listed.
pub fn project_of(shared: &Shared, host: DeviceId, id: &WorktreeId) -> Option<PathBuf> {
    shared.lists.projects.lock().project_of(host, id)
}

/// A project of `host`'s has other worktrees now, as `followed` says: the list is handed on.
pub fn worktrees_changed(shared: &Shared, host: DeviceId, followed: Followed) {
    let mut held = shared.lists.projects.lock();
    if held.told_worktrees(host, followed.project, followed.listing.worktrees) {
        shared.feed.update(Update::Projects(held.list()));
    }
}

/// Follows the worktrees of each of `projects` on `host` concurrently on its one connection,
/// records every listing that succeeded into the pool's list, and returns the first error if any
/// project could not be followed so the caller can retry.
fn follow_worktrees(
    shared: &Shared,
    host: DeviceId,
    services: &Services,
    projects: Vec<PathBuf>,
    asked: u64,
) -> Result<(), PhoneError> {
    let (listings, first_error) = std::thread::scope(|scope| {
        let following: Vec<_> = (projects.into_iter())
            .map(|project| {
                scope.spawn(move || {
                    let followed = shared.answer(host, services.workspace.follow_worktrees(&project));
                    (project, followed)
                })
            })
            .collect();
        let mut listings = Vec::new();
        let mut first_error = None;
        for following in following {
            match following.join() {
                Ok((project, Ok(listing))) => listings.push((project, listing.worktrees)),
                Ok((project, Err(error))) => {
                    log::debug!("couldn't follow {} on {host}: {error}", project.display());
                    first_error.get_or_insert(error);
                }
                Err(_) => {
                    log::warn!("following a project on {host} stopped");
                    first_error
                        .get_or_insert_with(|| PhoneError::Failed("following a project stopped".into()));
                }
            }
        }
        (listings, first_error)
    });
    if !listings.is_empty() {
        let mut held = shared.lists.projects.lock();
        let mut changed = false;
        for (project, worktrees) in listings {
            changed |= held.listed(host, project, worktrees, asked);
        }
        if changed {
            shared.feed.update(Update::Projects(held.list()));
        }
    }
    first_error.map_or(Ok(()), Err)
}

/// `host`'s threads, watched from now on.
pub fn threads(shared: &Arc<Shared>, host: DeviceId) -> Result<Vec<ListedThread>, PhoneError> {
    let services = shared.services(host)?;
    let threads = shared.answer(host, services.chats.follow_threads())?;
    let threads: Vec<ListedThread> = threads.into_iter().map(Into::into).collect();
    shared.lists.threads.lock().insert(host, threads.clone());
    Ok(threads)
}

/// Changes the list of `host`'s threads as `change` does, and hands it on, if it's watched.
fn change_threads(shared: &Shared, host: DeviceId, change: impl FnOnce(&mut Vec<ListedThread>)) {
    let mut watched = shared.lists.threads.lock();
    if let Some(threads) = watched.get_mut(&host) {
        change(threads);
        let threads = threads.clone();
        shared.feed.update(Update::Threads { host, threads });
    }
}

/// A thread of `host`'s changed, as `summary` says.
pub fn summary(shared: &Shared, host: DeviceId, summary: ThreadSummary) {
    change_threads(shared, host, |threads| {
        match threads.iter_mut().find(|listed| listed.summary.id == summary.id) {
            Some(listed) => *listed = summary.into(),
            None => threads.insert(0, summary.into()),
        }
    });
}

/// A thread of `host`'s is no more.
pub fn removed(shared: &Shared, host: DeviceId, thread: &ThreadId) {
    change_threads(shared, host, |threads| {
        threads.retain(|listed| listed.summary.id != *thread);
    });
}

/// The person has seen `thread` on `host`, so what it says it has new isn't.
pub fn seen(shared: &Shared, host: DeviceId, thread: &ThreadId) {
    change_threads(shared, host, |threads| {
        if let Some(listed) = threads.iter_mut().find(|listed| listed.summary.id == *thread) {
            let summary = ThreadSummary {
                unread: false,
                ..listed.summary.clone()
            };
            *listed = summary.into();
        }
    });
}

/// Watches `host`'s threads again and hands them on, if they were watched; returns `true` when
/// threads are up to date or weren't watched, `false` when the host failed to answer.
pub fn rewatch_threads(shared: &Arc<Shared>, host: DeviceId) -> bool {
    if !shared.lists.threads.lock().contains_key(&host) {
        return true;
    }
    match threads(shared, host) {
        Ok(threads) => {
            shared.feed.update(Update::Threads { host, threads });
            true
        }
        Err(error) => {
            log::debug!("couldn't watch {host}'s threads again: {error}");
            false
        }
    }
}

/// Retries `attempt` with exponential backoff while `host`'s connection is up, stopping once
/// `attempt` returns `true`, `host` disconnects or reconnects (in which case [`resume`] owns
/// recovery), `host` is forgotten, or the phone stops.
pub fn retry_while_connected(shared: &Shared, host: DeviceId, mut attempt: impl FnMut() -> bool) {
    let wake = shared.lists.watch_wake(host);
    let mut wait = shared.config.heartbeat.min(Duration::from_secs(1));
    let max_wait = shared.config.heartbeat * LONGEST_WAIT;
    while !shared.is_stopped() && shared.connections.is_up(&host) {
        if attempt() {
            return;
        }
        if !shared.connections.is_up(&host) {
            return;
        }
        select! {
            recv(shared.stop) -> _ => return,
            recv(wake) -> _ => return,
            default(wait) => {},
        }
        wait = (wait * 2).min(max_wait);
    }
}

/// `host`'s connection is up again: everything followed there is asked for anew, on a thread of
/// its own, since the connection it was followed on ended.
pub fn resume(shared: &Arc<Shared>, host: DeviceId) {
    shared.lists.wake(&host);
    let resuming = Arc::clone(shared);
    let spawned = std::thread::Builder::new()
        .name("phone-resume".into())
        .spawn(move || {
            std::thread::scope(|scope| {
                scope.spawn(|| relist_projects(&resuming, host));
                scope.spawn(|| chats::recover(&resuming, host));
                scope.spawn(|| terminals::relist(&resuming, host));
                follows::resume(&resuming);
            });
        });
    if let Err(error) = spawned {
        log::warn!("couldn't follow {host} again: {error}");
    }
}
