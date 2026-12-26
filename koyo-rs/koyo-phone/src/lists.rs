//! The lists the home is made of, followed once asked for (`docs/remote.md` D13, one shared list
//! per host): each followed host's projects with the worktrees of every one (`projects`), as the
//! workspace service says a project was added or removed or a project's worktrees changed; a
//! host's threads, watched as the agent host says each one changed or went; and its terminals
//! (`terminals`). Each is what its host said last: one that can't be reached keeps what it listed
//! last, and one removed takes it along; each a revision that moves as it changes (`answered`),
//! which the home takes it by (`home`). Each is asked for by its keeper (`follows`), again as its
//! service comes back or its host's connection is up again.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_chat_api::ids::ThreadId;
use koyo_chat_api::model::ThreadSummary;
use koyo_pool_api::DeviceId;
use koyo_workspace_api::{self as workspace, Project, WorktreeId};
use parking_lot::Mutex;

use crate::answered::Answered;
use crate::error::PhoneError;
use crate::follows;
use crate::home::Part;
use crate::projects::Held;
use crate::projects::list::OneList;
use crate::services::Services;
use crate::shared::Shared;
use crate::update::ListedThread;

pub mod terminals;


/// What's followed of each host.
#[derive(Default)]
pub struct Lists {
    /// What each host whose projects are followed last listed of them.
    projects: Mutex<Held>,
    /// Each host's threads, as last told, once they were.
    threads: Mutex<Answered<Vec<Arc<ListedThread>>>>,
    /// What each host last said of its terminals.
    terminals: terminals::Terminals,
}

/// Forgets what's followed of `host`: it was removed, and its projects leave the list.
pub fn forget(shared: &Shared, host: &DeviceId) {
    shared.lists.threads.lock().remove(host);
    shared.lists.terminals.forget(host);
    if shared.lists.projects.lock().forget(host) {
        shared.feed.changed();
    }
}

/// Asks for `host`'s projects and the worktrees of each, followed from now on, and makes the home
/// again as each is taken in. What `host` says unasked meanwhile is taken in too, and beats what its calls
/// answer (`projects`).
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
        shared.feed.changed();
        held.asked()
    };
    follow_worktrees(shared, host, &services, folders, asked_worktrees)
}

/// `host` lists `projects` now, one added or removed there: the home is made again, and again
/// once each new one's worktrees are followed, all of them asked for again where one's can't be.
pub fn projects_changed(shared: &Arc<Shared>, host: DeviceId, projects: Vec<Project>) {
    let (new, asked) = {
        let mut held = shared.lists.projects.lock();
        let Some(new) = held.told(host, projects) else {
            return;
        };
        shared.feed.changed();
        (new, held.asked())
    };
    if new.is_empty() {
        return;
    }
    let Ok(services) = shared.services(host) else {
        return;
    };
    if follow_worktrees(shared, host, &services, new, asked).is_err() {
        follows::wake_part(shared, host, Part::Projects);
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

/// The id of the worktree at `path` on `host`, as last listed.
pub fn worktree_id(shared: &Shared, host: DeviceId, path: &Path) -> Option<WorktreeId> {
    shared.lists.projects.lock().worktree_id(host, path)
}

/// The main checkout of the project of the worktree `id` on `host`, as last listed.
pub fn project_of(shared: &Shared, host: DeviceId, id: &WorktreeId) -> Option<PathBuf> {
    shared.lists.projects.lock().project_of(host, id)
}

/// A project of `host`'s has other worktrees now, as `followed` says: the home is made again.
pub fn worktrees_changed(shared: &Shared, host: DeviceId, followed: workspace::Followed) {
    let told = (shared.lists.projects.lock()).told_worktrees(
        host,
        followed.project,
        followed.listing.worktrees,
    );
    if told {
        shared.feed.changed();
    }
}

/// Numbers every listing of projects taken in from now on after `kept`, the newest the home kept
/// from a run before this one.
pub fn number_from(shared: &Shared, kept: u64) {
    shared.lists.projects.lock().number_from(kept);
}

/// Takes what `host` lists of its projects now into `taken`, the home's, once it listed them:
/// whether that changed it.
pub fn take_projects(shared: &Shared, host: DeviceId, taken: &mut OneList) -> bool {
    let held = shared.lists.projects.lock();
    held.listing(&host)
        .is_some_and(|listed| taken.take(host, listed))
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
            shared.feed.changed();
        }
    }
    first_error.map_or(Ok(()), Err)
}

/// Asks for `host`'s threads, watched from now on, and makes the home again.
pub fn threads(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    let services = shared.services(host)?;
    let threads = shared.answer(host, services.chats.follow_threads())?;
    let threads = threads.into_iter().map(|summary| Arc::new(summary.into())).collect();
    if shared.lists.threads.lock().set(host, threads) {
        shared.feed.changed();
    }
    Ok(())
}

/// Takes `host`'s threads as last told into `taken`, the home's, where they changed since: whether
/// they did.
pub fn take_threads(
    shared: &Shared,
    host: DeviceId,
    taken: &mut Answered<Vec<Arc<ListedThread>>>,
) -> bool {
    taken.take(&shared.lists.threads.lock(), host)
}

/// Changes the list of `host`'s threads as `change` does, which says whether it changed it, and
/// makes the home again when it did, if it's watched.
fn change_threads(
    shared: &Shared,
    host: DeviceId,
    change: impl FnOnce(&mut Vec<Arc<ListedThread>>) -> bool,
) {
    if shared.lists.threads.lock().change(&host, change) {
        shared.feed.changed();
    }
}

/// A thread of `host`'s changed, as `summary` says.
pub fn summary(shared: &Shared, host: DeviceId, summary: ThreadSummary) {
    let told = Arc::new(ListedThread::from(summary));
    change_threads(shared, host, |threads| {
        match threads.iter_mut().find(|listed| listed.summary.id == told.summary.id) {
            Some(listed) if *listed == told => return false,
            Some(listed) => *listed = told,
            None => threads.insert(0, told),
        }
        true
    });
}

/// A thread of `host`'s is no more.
pub fn removed(shared: &Shared, host: DeviceId, thread: &ThreadId) {
    change_threads(shared, host, |threads| {
        let before = threads.len();
        threads.retain(|listed| listed.summary.id != *thread);
        threads.len() != before
    });
}

/// The person has seen `thread` on `host`, so what it says it has new isn't; whether it said so.
pub fn seen(shared: &Shared, host: DeviceId, thread: &ThreadId) -> bool {
    let mut unread = false;
    change_threads(shared, host, |threads| {
        let unseen = |listed: &&mut Arc<ListedThread>| {
            listed.summary.id == *thread && listed.summary.unread
        };
        let Some(listed) = threads.iter_mut().find(unseen) else {
            return false;
        };
        let summary = ThreadSummary {
            unread: false,
            ..listed.summary.clone()
        };
        *listed = Arc::new(summary.into());
        unread = true;
        true
    });
    unread
}


#[cfg(test)]
mod tests {
    use koyo_chat_api::activity::Activity;

    use super::*;
    use crate::fixtures::{shared, thread};

    #[test]
    fn a_thread_seen_already_unknown_or_told_as_it_was_changes_nothing() {
        let (phone, mac, _going) = shared("lists-unchanged");
        let chat = thread("c1", "/w/koyo", true, Activity::default());
        phone.lists.threads.lock().set(mac, vec![Arc::clone(&chat)]);
        let revision = || phone.lists.threads.lock().revision(&mac);
        let listed = revision();
        seen(&phone, mac, &chat.summary.id);
        removed(&phone, mac, &ThreadId("c9".to_owned()));
        summary(&phone, mac, chat.summary.clone());
        assert_eq!(revision(), listed);

        let unread = ThreadSummary {
            unread: true,
            ..chat.summary.clone()
        };
        summary(&phone, mac, unread);
        let told = revision();
        assert_ne!(told, listed, "a chat unread");
        seen(&phone, mac, &chat.summary.id);
        assert_ne!(revision(), told, "and seen");
        assert_eq!(phone.lists.threads.lock().get(&mac), Some(&vec![chat]));
    }
}
