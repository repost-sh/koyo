//! Following a worktree's environment (`environment.follow`, `docs/cloud.md` 4.2 step 4): what
//! its checkout has written in `.koyo/` and its save, as [`Service::environment_of`] reads them,
//! sent to each connection that follows it each time either changes. Each environment followed
//! has a thread of its own, woken as its container's making ends (`worktrees::make`), by its
//! container's keeper as its watcher sees `.koyo/` change (`worktrees::keeper`) and by its save
//! at each step (`save`), which lets a burst settle, reads the environment again, off the
//! keeper's thread, and sends it only when it differs from what it sent last, noting in the log
//! how long each read took and how many followers it reached, or that it was as sent last. It
//! ends when its last follower's connection does.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use koyo_workspace_control::{
    Code, Environment, Failure, FollowedEnvironment, ServerFrame, WorktreeId,
};
use parking_lot::Mutex;

use crate::cloud::worktrees::InContainer;
use crate::follow::{MOST_SETTLE, SETTLE, Subscriber};
use crate::service::Service;

/// The environments followed, each by its worktree's id.
#[derive(Default)]
pub struct EnvironmentFollows {
    followed: Mutex<HashMap<WorktreeId, Followed>>,
    next: AtomicU64,
}

/// An environment followed.
struct Followed {
    /// Tells this follow from a later one of the same worktree.
    id: u64,
    subscribers: Vec<Subscriber>,
    wake: Sender<()>,
}

/// An environment's follow's thread: whose it is, its container, and what it sent last.
struct Following {
    service: Arc<Service>,
    id: u64,
    project: PathBuf,
    worktree: WorktreeId,
    name: String,
    woken: Receiver<()>,
    last: Environment,
}

impl EnvironmentFollows {
    /// Wakes the follow of the environment of the worktree `worktree`, if it's followed.
    pub fn changed(&self, worktree: &WorktreeId) {
        if let Some(followed) = self.followed.lock().get(worktree) {
            let _ = followed.wake.send(());
        }
    }

    /// Ends the follow of the environment of the worktree `worktree` by the connection
    /// `connection`.
    fn unsubscribe(&self, worktree: &WorktreeId, connection: u64) {
        let mut followed = self.followed.lock();
        if let Some(each) = followed.get_mut(worktree) {
            (each.subscribers).retain(|known| known.connection != connection);
            if each.subscribers.is_empty() {
                followed.remove(worktree);
            }
        }
    }

    /// Ends what the connection `connection` followed.
    pub fn forget(&self, connection: u64) {
        let mut followed = self.followed.lock();
        for each in followed.values_mut() {
            (each.subscribers).retain(|known| known.connection != connection);
        }
        followed.retain(|_, each| !each.subscribers.is_empty());
    }
}

impl Service {
    /// Follows the environment of the worktree `worktree` of `project` for `subscriber`, and
    /// says it as it is now: after the follow is armed, so no change between the two goes
    /// unsent.
    pub(crate) fn follow_environment(
        self: &Arc<Self>,
        project: &Path,
        worktree: &WorktreeId,
        subscriber: Subscriber,
    ) -> Result<Environment, Failure> {
        self.listed(project)?;
        let name = match self.in_container(project, worktree)? {
            Some(InContainer::Made(name)) => name,
            Some(InContainer::Making(making)) => making.name,
            None => return Err(self.no_container(worktree)),
        };
        let follows = &self.follows.environments;
        let unread = |error: String| Failure::new(Code::Internal, error);
        let mut followed = follows.followed.lock();
        if let Some(each) = followed.get_mut(worktree) {
            let connection = subscriber.connection;
            (each.subscribers).retain(|known| known.connection != connection);
            each.subscribers.push(subscriber);
            drop(followed);
            return (self.environment_of(worktree, &name))
                .inspect_err(|_| follows.unsubscribe(worktree, connection))
                .map_err(unread);
        }
        let (wake, woken) = crossbeam_channel::unbounded();
        let id = follows.next.fetch_add(1, Ordering::Relaxed);
        let subscribers = vec![subscriber];
        followed.insert(worktree.clone(), Followed { id, subscribers, wake });
        drop(followed);
        let end = || {
            let mut followed = follows.followed.lock();
            if followed.get(worktree).is_some_and(|each| each.id == id) {
                followed.remove(worktree);
            }
        };
        let now = self.environment_of(worktree, &name).inspect_err(|_| end()).map_err(unread)?;
        let following = Following {
            service: Arc::clone(self),
            id,
            project: project.to_owned(),
            worktree: worktree.clone(),
            name,
            woken,
            last: now.clone(),
        };
        let started = std::thread::Builder::new()
            .name("workspace-environment".into())
            .spawn(move || following.run());
        if let Err(error) = started {
            end();
            return Err(Failure::new(Code::Internal, format!("Couldn't follow it: {error}")));
        }
        Ok(now)
    }

    /// Tells the followers of the environment of the worktree `worktree` that it may have
    /// changed.
    pub(crate) fn environment_changed(&self, worktree: &WorktreeId) {
        self.follows.environments.changed(worktree);
    }

    /// The refusal of the worktree `worktree`, which has no container on the server.
    pub(crate) fn no_container(&self, worktree: &WorktreeId) -> Failure {
        let host = &self.host.name;
        Failure::new(Code::NotFound, format!("No container of {worktree} runs on {host}."))
    }
}

impl Following {
    fn run(mut self) {
        while self.woken.recv().is_ok() {
            if !self.settle() {
                return;
            }
            let reading = Instant::now();
            let read = self.service.environment_of(&self.worktree, &self.name);
            let took = reading.elapsed();
            match read {
                Ok(now) if now == self.last => {
                    log::info!("read the environment of {} in {took:?}: as sent last", self.name);
                }
                Ok(now) => {
                    self.last = now.clone();
                    let told = self.tell(now);
                    log::info!("read the environment of {} in {took:?}: sent to {told}", self.name);
                }
                Err(error) => log::warn!("couldn't read the environment of {}: {error}", self.name),
            }
        }
    }

    /// Waits for a burst of wakes to end: whether the follow goes on.
    fn settle(&self) -> bool {
        let until = Instant::now() + MOST_SETTLE;
        loop {
            match self.woken.recv_timeout(SETTLE) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => return true,
                Err(RecvTimeoutError::Disconnected) => return false,
            }
            if Instant::now() >= until {
                return true;
            }
        }
    }

    /// Sends `environment` to every follower, and lets go of those whose connection is gone:
    /// how many it reached.
    fn tell(&self, environment: Environment) -> usize {
        let follows = &self.service.follows.environments;
        let mine = |each: &&mut Followed| each.id == self.id;
        let subscribers = (follows.followed.lock().get_mut(&self.worktree))
            .filter(mine)
            .map(|each| each.subscribers.clone())
            .unwrap_or_default();
        let frame = ServerFrame::Environment(FollowedEnvironment {
            project: self.project.clone(),
            worktree: self.worktree.clone(),
            environment,
        });
        let gone: Vec<u64> = (subscribers.iter())
            .filter(|subscriber| subscriber.writer.send(&frame).is_err())
            .map(|subscriber| subscriber.connection)
            .collect();
        if gone.is_empty() {
            return subscribers.len();
        }
        let mut followed = follows.followed.lock();
        if let Some(each) = followed.get_mut(&self.worktree).filter(mine) {
            each.subscribers.retain(|known| !gone.contains(&known.connection));
            if each.subscribers.is_empty() {
                followed.remove(&self.worktree);
            }
        }
        subscribers.len() - gone.len()
    }
}
