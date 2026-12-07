//! The lists a phone shows of a host, followed once asked for (`docs/remote.md` D13, one shared
//! list per host): its projects, as the workspace service says one was added or removed; its
//! threads, watched as the agent host says each one changed or went; its terminals, listed again
//! whenever one opens, closes or is renamed there; and the worktrees of the projects it follows.
//! Each is handed on whole as it changes (`Update::Projects`, `Update::Threads`,
//! `Update::Terminals`, `Update::Worktrees`), and asked for again when the connection that
//! carried it is back, or the host's control connection is, so a list on screen is what its
//! host lists now.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use koyo_agent_wire::protocol::ids::ThreadId;
use koyo_agent_wire::protocol::methods::{Empty, ThreadsWatch};
use koyo_agent_wire::protocol::model::ThreadSummary;
use koyo_gateway_wire::DeviceId;
use koyo_term_wire::EventKind;
use koyo_workspace_wire::Project;
use parking_lot::Mutex;

use crate::error::PhoneError;
use crate::shared::Shared;
use crate::update::Update;
use crate::{chats, terminals};

/// What's followed of each host.
#[derive(Default)]
pub struct Lists {
    /// The hosts whose projects are followed.
    projects: Mutex<HashSet<DeviceId>>,
    /// The hosts whose threads are watched, each with its list as last told.
    threads: Mutex<HashMap<DeviceId, Vec<ThreadSummary>>>,
    /// The hosts whose terminals are followed.
    terminals: Mutex<HashSet<DeviceId>>,
    /// The projects whose worktrees are followed, on each host.
    worktrees: Mutex<HashMap<DeviceId, HashSet<PathBuf>>>,
}

impl Lists {
    /// Forgets what's followed of `host`: it was removed.
    pub fn forget(&self, host: &DeviceId) {
        self.projects.lock().remove(host);
        self.threads.lock().remove(host);
        self.terminals.lock().remove(host);
        self.worktrees.lock().remove(host);
    }
}

/// `host`'s projects, followed from now on.
pub fn projects(shared: &Arc<Shared>, host: DeviceId) -> Result<Vec<Project>, PhoneError> {
    let services = shared.services(host)?;
    let projects = shared.answer(host, services.workspace.follow_projects())?;
    shared.lists.projects.lock().insert(host);
    Ok(projects)
}

/// Follows `host`'s projects again and hands them on, if they were followed.
pub fn relist_projects(shared: &Arc<Shared>, host: DeviceId) {
    if !shared.lists.projects.lock().contains(&host) {
        return;
    }
    match projects(shared, host) {
        Ok(projects) => shared.feed.update(Update::Projects { host, projects }),
        Err(error) => log::debug!("couldn't follow {host}'s projects again: {error}"),
    }
}

/// `host`'s threads, watched from now on.
pub fn threads(shared: &Arc<Shared>, host: DeviceId) -> Result<Vec<ThreadSummary>, PhoneError> {
    let services = shared.services(host)?;
    let threads = shared.answer(host, services.chats.request::<ThreadsWatch>(&Empty {}))?;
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
pub fn lists_change(event: &EventKind) -> bool {
    matches!(
        event,
        EventKind::Opened { .. }
            | EventKind::Closed
            | EventKind::Renamed { .. }
            | EventKind::Title { .. }
    )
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

/// `project`'s worktrees on `host` are followed from now on.
pub fn followed(shared: &Shared, host: DeviceId, project: PathBuf) {
    shared
        .lists
        .worktrees
        .lock()
        .entry(host)
        .or_default()
        .insert(project);
}

/// Follows each project followed on `host` again and hands its worktrees on.
pub fn refollow_projects(shared: &Arc<Shared>, host: DeviceId) {
    let projects: Vec<PathBuf> = (shared.lists.worktrees.lock().get(&host))
        .map(|projects| projects.iter().cloned().collect())
        .unwrap_or_default();
    if projects.is_empty() {
        return;
    }
    let Ok(services) = shared.services(host) else {
        return;
    };
    for project in projects {
        match shared.answer(host, services.workspace.follow(&project)) {
            Ok(listing) => shared.feed.update(Update::Worktrees {
                host,
                followed: koyo_workspace_wire::Followed {
                    project,
                    worktrees: listing.worktrees,
                    user: listing.user,
                },
            }),
            Err(error) => log::debug!("couldn't follow {} again: {error}", project.display()),
        }
    }
}

/// `host`'s control connection is up again: everything followed there is asked for anew, on a
/// thread of its own, since a connection to one of its services may have ended meanwhile.
pub fn resume(shared: &Arc<Shared>, host: DeviceId) {
    let resuming = Arc::clone(shared);
    let spawned = std::thread::Builder::new()
        .name("phone-resume".into())
        .spawn(move || {
            relist_projects(&resuming, host);
            rewatch_threads(&resuming, host);
            relist_terminals(&resuming, host);
            refollow_projects(&resuming, host);
            chats::reopen(&resuming, host);
        });
    if let Err(error) = spawned {
        log::warn!("couldn't follow {host} again: {error}");
    }
}
