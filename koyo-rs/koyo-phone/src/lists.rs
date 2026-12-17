//! The lists a phone shows, followed once asked for (`docs/remote.md` D13, one shared list per
//! host): the pool's projects as one list (`projects`), each followed host's with the worktrees of
//! every one, as the workspace service says a project was added or removed or a project's worktrees
//! changed; a host's threads, watched as the agent host says each one changed or went; and its
//! terminals, listed again whenever one opens, closes or is renamed there. Each is handed on whole
//! as it changes (`Update::Projects`, `Update::Threads`, `Update::Terminals`), and asked for again
//! when the host's connection, which carried it, is back, so a list on screen is what its hosts
//! list now. A host that can't be reached keeps what it listed last; one removed takes it along.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_chat_api::ids::ThreadId;
use koyo_chat_api::model::ThreadSummary;
use koyo_pool_api::DeviceId;
use koyo_term_api::EventKind;
use koyo_workspace_api::{self as workspace, Followed, Project, WorktreeId};
use parking_lot::Mutex;

use crate::error::PhoneError;
use crate::projects::Held;
use crate::services::Services;
use crate::shared::Shared;
use crate::update::Update;
use crate::{chats, macs, terminals};

/// What's followed of each host.
#[derive(Default)]
pub struct Lists {
    /// What each host whose projects are followed last listed of them.
    projects: Mutex<Held>,
    /// The hosts whose threads are watched, each with its list as last told.
    threads: Mutex<HashMap<DeviceId, Vec<ThreadSummary>>>,
    /// The hosts whose terminals are followed.
    terminals: Mutex<HashSet<DeviceId>>,
}

/// Forgets what's followed of `host`: it was removed, and its projects leave the list.
pub fn forget(shared: &Shared, host: &DeviceId) {
    shared.lists.threads.lock().remove(host);
    shared.lists.terminals.lock().remove(host);
    let mut projects = shared.lists.projects.lock();
    if projects.forget(host) {
        shared.feed.update(Update::Projects(projects.list()));
    }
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
    {
        let mut held = shared.lists.projects.lock();
        held.answered(host, projects, asked);
        shared.feed.update(Update::Projects(held.list()));
    }
    let listings = follow_each(shared, host, &services, folders);
    let mut held = shared.lists.projects.lock();
    for (project, worktrees) in listings {
        held.listed(host, project, worktrees, asked);
    }
    shared.feed.update(Update::Projects(held.list()));
    Ok(())
}

/// Follows `host`'s projects and the worktrees of each from now on, as [`projects`] does, unless
/// they're followed already: every change to them then comes as it is.
pub fn follow(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    if shared.lists.projects.lock().follows(&host) {
        return Ok(());
    }
    projects(shared, host)
}

/// Follows `host`'s projects again and hands the list on, if they were followed.
pub fn relist_projects(shared: &Arc<Shared>, host: DeviceId) {
    if !shared.lists.projects.lock().follows(&host) {
        return;
    }
    if let Err(error) = projects(shared, host) {
        log::debug!("couldn't follow {host}'s projects again: {error}");
    }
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
    let listings = follow_each(shared, host, &services, new);
    let mut held = shared.lists.projects.lock();
    for (project, worktrees) in listings {
        held.listed(host, project, worktrees, asked);
    }
    shared.feed.update(Update::Projects(held.list()));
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

/// A project of `host`'s has other worktrees now, as `followed` says: the list is handed on.
pub fn worktrees_changed(shared: &Shared, host: DeviceId, followed: Followed) {
    let mut held = shared.lists.projects.lock();
    if held.told_worktrees(host, followed.project, followed.listing.worktrees) {
        shared.feed.update(Update::Projects(held.list()));
    }
}

/// The worktrees of each of `projects` on `host`, followed from now on, all asked at once on its
/// one connection: those that could be.
fn follow_each(
    shared: &Shared,
    host: DeviceId,
    services: &Services,
    projects: Vec<PathBuf>,
) -> Vec<(PathBuf, Vec<workspace::Worktree>)> {
    std::thread::scope(|scope| {
        let following: Vec<_> = (projects.into_iter())
            .map(|project| {
                scope.spawn(move || {
                    let followed = shared.answer(host, services.workspace.follow_worktrees(&project));
                    (project, followed)
                })
            })
            .collect();
        (following.into_iter())
            .filter_map(|following| match following.join() {
                Ok((project, Ok(listing))) => Some((project, listing.worktrees)),
                Ok((project, Err(error))) => {
                    log::debug!("couldn't follow {} on {host}: {error}", project.display());
                    None
                }
                Err(_) => {
                    log::warn!("following a project on {host} stopped");
                    None
                }
            })
            .collect()
    })
}

/// `host`'s threads, watched from now on.
pub fn threads(shared: &Arc<Shared>, host: DeviceId) -> Result<Vec<ThreadSummary>, PhoneError> {
    let services = shared.services(host)?;
    let threads = shared.answer(host, services.chats.follow_threads())?;
    shared.lists.threads.lock().insert(host, threads.clone());
    Ok(threads)
}

/// A thread of `host`'s changed, as `summary` says: its list is handed on, if it's watched.
pub fn summary(shared: &Shared, host: DeviceId, summary: ThreadSummary) {
    let threads = {
        let mut watched = shared.lists.threads.lock();
        let Some(threads) = watched.get_mut(&host) else {
            return;
        };
        match threads.iter_mut().find(|listed| listed.id == summary.id) {
            Some(listed) => *listed = summary,
            None => threads.insert(0, summary),
        }
        threads.clone()
    };
    shared.feed.update(Update::Threads { host, threads });
}

/// A thread of `host`'s is no more: its list is handed on, if it's watched.
pub fn removed(shared: &Shared, host: DeviceId, thread: &ThreadId) {
    let threads = {
        let mut watched = shared.lists.threads.lock();
        let Some(threads) = watched.get_mut(&host) else {
            return;
        };
        threads.retain(|listed| listed.id != *thread);
        threads.clone()
    };
    shared.feed.update(Update::Threads { host, threads });
}

/// `host`'s terminals are followed from now on.
pub fn follow_terminals(shared: &Shared, host: DeviceId) {
    shared.lists.terminals.lock().insert(host);
}

/// Whether a terminal event changes what a list shows of it: one opened, closed or renamed.
/// Terminal window title changes (`EventKind::Title`) are ignored so CLI spinner ticks never
/// trigger relist RPCs or redundant list updates.
fn lists_change(event: &EventKind) -> bool {
    matches!(
        event,
        EventKind::Opened { .. } | EventKind::Closed | EventKind::Renamed { .. }
    )
}

/// Handles a terminal daemon event on `host`, relisting terminals only when the list changed.
pub fn terminal_event(shared: &Arc<Shared>, host: DeviceId, event: &EventKind) {
    if lists_change(event) {
        relist_terminals(shared, host);
    }
}

/// Lists `host`'s terminals again and hands them on, if they're followed.
pub fn relist_terminals(shared: &Arc<Shared>, host: DeviceId) {
    if !shared.lists.terminals.lock().contains(&host) {
        return;
    }
    match terminals::list(shared, host, None) {
        Ok(terminals) => shared.feed.update(Update::Terminals { host, terminals }),
        Err(error) => log::debug!("couldn't list {host}'s terminals again: {error}"),
    }
}

/// Watches `host`'s threads again and hands them on, if they were watched.
pub fn rewatch_threads(shared: &Arc<Shared>, host: DeviceId) {
    if !shared.lists.threads.lock().contains_key(&host) {
        return;
    }
    match threads(shared, host) {
        Ok(threads) => shared.feed.update(Update::Threads { host, threads }),
        Err(error) => log::debug!("couldn't watch {host}'s threads again: {error}"),
    }
}

/// `host`'s connection is up again: everything followed there is asked for anew, on a thread of
/// its own, since the connection it was followed on ended.
pub fn resume(shared: &Arc<Shared>, host: DeviceId) {
    let resuming = Arc::clone(shared);
    let spawned = std::thread::Builder::new()
        .name("phone-resume".into())
        .spawn(move || {
            relist_projects(&resuming, host);
            rewatch_threads(&resuming, host);
            relist_terminals(&resuming, host);
            chats::reopen(&resuming, host);
            macs::resume(&resuming);
        });
    if let Err(error) = spawned {
        log::warn!("couldn't follow {host} again: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::lists_change;
    use koyo_term_api::EventKind;
    use std::collections::BTreeSet;

    #[test]
    fn title_events_do_not_trigger_full_terminal_relist() {
        assert!(!lists_change(&EventKind::Title {
            title: "⠋ thinking".to_owned(),
        }));
        assert!(lists_change(&EventKind::Closed));
        assert!(lists_change(&EventKind::Renamed {
            name: "shell".to_owned(),
            title: None,
            labels: BTreeSet::new(),
        }));
    }
}
