//! Following a worktree's environment (`environment.follow`, `docs/cloud.md` 4.2 step 4): what
//! its checkout has written in `.koyo/` and its save, as [`Service::environment_of`] reads them,
//! sent to each connection that follows it as soon as it's read, then each time either changes.
//! Each environment followed has a thread of its own, the one that sends it, so what a follower
//! hears comes in the order it was read. It reads the environment as the follow begins, then
//! again each time it's woken: as a follower joins, which first hears what was sent last; as its
//! container's making ends (`worktrees::make`); by its container's keeper as its watcher sees
//! `.koyo/` change (`worktrees::keeper`); and by its save at each step (`save`), or as the step
//! under way goes on, when it sends what it read last with the save as it is now, as nothing
//! written changed. It lets a burst of wakes settle first, reads off the keeper's thread, and
//! sends what's read only when it differs from what it sent last: the cheap parts as soon as
//! they're read, then the rest, a part still being read keeping what was read of it last. Each
//! read is noted in the log: how long it took, and its first part, and how many followers it
//! reached, or that it was as sent last. It ends when its last follower's connection does.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use koyo_workspace_control::{
    Code, Environment, Failure, FollowedEnvironment, Part, ServerFrame, WorktreeId,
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
    wake: Sender<Wake>,
}

/// Why a follow's thread is woken.
#[derive(Clone, Copy)]
enum Wake {
    /// The environment may have changed.
    Changed,
    /// The step its save is at goes on: what's written is as it was read.
    Saving,
    /// A connection joined the follow: its id.
    Joined(u64),
}

/// The wakes of a burst: the connections that joined, and whether what's written is to be read
/// again, or only the save's step under way sent as it goes now.
#[derive(Default)]
struct Burst {
    joined: Vec<u64>,
    read: bool,
}

impl Burst {
    fn note(&mut self, wake: Wake) {
        match wake {
            Wake::Changed => self.read = true,
            Wake::Saving => {}
            Wake::Joined(connection) => {
                self.joined.push(connection);
                self.read = true;
            }
        }
    }
}

/// An environment's follow's thread: whose it is, its container, and what it sent last.
struct Following {
    service: Arc<Service>,
    id: u64,
    project: PathBuf,
    worktree: WorktreeId,
    name: String,
    woken: Receiver<Wake>,
    last: Option<Environment>,
}

impl EnvironmentFollows {
    /// Wakes the follow of the environment of the worktree `worktree`, if it's followed.
    pub fn changed(&self, worktree: &WorktreeId) {
        self.wake(worktree, Wake::Changed);
    }

    /// Wakes the follow of the environment of the worktree `worktree`, if it's followed, to send
    /// how its save's step under way goes now.
    pub fn saving(&self, worktree: &WorktreeId) {
        self.wake(worktree, Wake::Saving);
    }

    fn wake(&self, worktree: &WorktreeId, wake: Wake) {
        if let Some(followed) = self.followed.lock().get(worktree) {
            let _ = followed.wake.send(wake);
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
    /// Follows the environment of the worktree `worktree` of `project` for `subscriber`, who
    /// hears it from the follow's thread: as it's read now, what was sent last first when the
    /// follow was under way.
    pub(crate) fn follow_environment(
        self: &Arc<Self>,
        project: &Path,
        worktree: &WorktreeId,
        subscriber: Subscriber,
    ) -> Result<(), Failure> {
        self.listed(project)?;
        let name = match self.in_container(project, worktree)? {
            Some(InContainer::Made(name)) => name,
            Some(InContainer::Making(making)) => making.name,
            None => return Err(self.no_container(worktree)),
        };
        let follows = &self.follows.environments;
        let connection = subscriber.connection;
        let mut followed = follows.followed.lock();
        if let Some(each) = followed.get_mut(worktree) {
            (each.subscribers).retain(|known| known.connection != connection);
            each.subscribers.push(subscriber);
            let _ = each.wake.send(Wake::Joined(connection));
            return Ok(());
        }
        let (wake, woken) = crossbeam_channel::unbounded();
        let id = follows.next.fetch_add(1, Ordering::Relaxed);
        let subscribers = vec![subscriber];
        followed.insert(worktree.clone(), Followed { id, subscribers, wake });
        drop(followed);
        let following = Following {
            service: Arc::clone(self),
            id,
            project: project.to_owned(),
            worktree: worktree.clone(),
            name,
            woken,
            last: None,
        };
        let started = std::thread::Builder::new()
            .name("workspace-environment".into())
            .spawn(move || following.run());
        if let Err(error) = started {
            let mut followed = follows.followed.lock();
            if followed.get(worktree).is_some_and(|each| each.id == id) {
                followed.remove(worktree);
            }
            return Err(Failure::new(Code::Internal, format!("Couldn't follow it: {error}")));
        }
        Ok(())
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
        self.read();
        while let Ok(wake) = self.woken.recv() {
            let mut burst = Burst::default();
            burst.note(wake);
            if !self.settle(&mut burst) {
                return;
            }
            if let Some(last) = self.last.clone() {
                self.tell(last, |subscriber| burst.joined.contains(&subscriber.connection));
            }
            match (burst.read, self.service.saving_now(&self.worktree), &self.last) {
                (false, Some(save), Some(last)) => {
                    let written = last.written.clone();
                    self.offer(Environment { written, save });
                }
                _ => self.read(),
            }
        }
    }

    /// Waits for a burst of wakes to end, noting them in `burst`: whether the follow goes on.
    fn settle(&self, burst: &mut Burst) -> bool {
        let until = Instant::now() + MOST_SETTLE;
        loop {
            match self.woken.recv_timeout(SETTLE) {
                Ok(wake) => burst.note(wake),
                Err(RecvTimeoutError::Timeout) => return true,
                Err(RecvTimeoutError::Disconnected) => return false,
            }
            if Instant::now() >= until {
                return true;
            }
        }
    }

    /// Reads the environment and sends what differs from what was sent last, part by part as
    /// it's read, then notes in the log how it went.
    fn read(&mut self) {
        let began = Instant::now();
        let mut reading = match self.service.environment_of(&self.worktree, &self.name) {
            Ok(reading) => reading,
            Err(error) => {
                log::warn!("couldn't read the environment of {}: {error}", self.name);
                return;
            }
        };
        let first = began.elapsed();
        let mut told = self.offer(reading.now());
        while reading.more() {
            told = self.offer(reading.now()).or(told);
        }
        let (took, name) = (began.elapsed(), &self.name);
        match told {
            Some(told) => log::info!(
                "read the environment of {name} in {took:?}, its first part in {first:?}: sent to \
                 {told}"
            ),
            None => log::info!(
                "read the environment of {name} in {took:?}, its first part in {first:?}: as sent \
                 last"
            ),
        }
    }

    /// Sends `now` to every follower unless it's what was sent last, a part still being read
    /// keeping what was read of it last: how many followers it reached.
    fn offer(&mut self, mut now: Environment) -> Option<usize> {
        if let Some(last) = &self.last {
            let packages = &last.written.nix.packages;
            if now.written.nix.packages == Part::Reading
                && matches!(packages, Part::Read(_) | Part::Unread { .. })
            {
                now.written.nix.packages = packages.clone();
            }
            if *last == now {
                return None;
            }
        }
        self.last = Some(now.clone());
        Some(self.tell(now, |_| true))
    }

    /// Sends `environment` to the followers `to` picks, and lets go of those whose connection
    /// is gone: how many it reached.
    fn tell(&self, environment: Environment, to: impl Fn(&Subscriber) -> bool) -> usize {
        let follows = &self.service.follows.environments;
        let mine = |each: &&mut Followed| each.id == self.id;
        let subscribers: Vec<Subscriber> = (follows.followed.lock().get_mut(&self.worktree))
            .filter(mine)
            .map(|each| (each.subscribers.iter()).filter(|known| to(known)).cloned().collect())
            .unwrap_or_default();
        let frame = ServerFrame::Environment(Box::new(FollowedEnvironment {
            project: self.project.clone(),
            worktree: self.worktree.clone(),
            environment,
        }));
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
