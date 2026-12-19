//! Following the host's projects (`FollowProjects`), projects' worktrees (`FollowWorktrees`) and
//! Cloud on the host (`FollowCloud`). Each follow is a stream of its own, whose end in the service
//! is a [`Follower`]: what it's sent waits in its queue until the stream takes it, and a follower
//! that falls [`FOLLOW_AHEAD`] states behind is let go, which ends its stream. The projects change
//! only as a client adds or removes one, and each change is sent to every follower of them as the
//! store takes it. A project's worktrees have one watch, shared by every follower of it, on the
//! folders whose changes can change its list (`Repo::metadata_dirs`). A burst of changes there
//! is let settle, the worktrees listed again, and the list sent to every follower when it
//! differs from the one sent last; when the repository's `config` was among them, the project's
//! key is read again first (`Service::rekey`). A watch ends when its last follower lets go, or
//! the project is removed. Cloud on the host changes as its preparation goes, and each change is
//! sent to every follower of it as the service keeps it. A worktree's environment, on a server,
//! is followed as `cloud::environment::follow` says, and its checkout as `checkouts` says. A move to the host is followed by its source
//! while it's received (`FollowReception`): each time the environment it needs begins or ends
//! being made, its followers are told, and as receiving ends, they're told how it ended and let
//! go, which ends their streams.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use koyo_git::{Place, Repo};
use koyo_workspace_control::{Cloud, Code, Failure, Listing, MoveId, Projects, Reception};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use parking_lot::Mutex;
use tokio::sync::mpsc;

use crate::checkouts::CheckoutFollows;
use crate::cloud::environment::follow::EnvironmentFollows;
use crate::service::Service;
use crate::store::Store;
use crate::wire;

/// How long a project's git folders must be quiet before its worktrees are listed again, so a
/// git command's many writes list them once.
pub(crate) const SETTLE: Duration = Duration::from_millis(50);
/// The longest a burst is let settle before they're listed anyway.
pub(crate) const MOST_SETTLE: Duration = Duration::from_millis(500);

/// How many states a follower may fall behind its stream before it's let go.
pub const FOLLOW_AHEAD: usize = 64;

/// A follow's end in the service: its id, and where its states go until its stream takes them.
#[derive(Debug)]
pub struct Follower<T> {
    pub id: u64,
    states: mpsc::Sender<T>,
}

impl<T> Clone for Follower<T> {
    fn clone(&self) -> Self {
        Follower {
            id: self.id,
            states: self.states.clone(),
        }
    }
}

impl<T> Follower<T> {
    /// Sends `state` to the follow's stream: whether it's still followed, which it isn't once
    /// its stream was let go or fell [`FOLLOW_AHEAD`] states behind.
    pub fn send(&self, state: T) -> bool {
        self.states.try_send(state).is_ok()
    }
}

type Watches = Arc<Mutex<HashMap<PathBuf, Watch>>>;

/// What's followed: the host's projects, projects' worktrees, and Cloud on the host.
#[derive(Default)]
pub struct Follows {
    /// The followers of the host's projects.
    projects: Mutex<Vec<Follower<Projects>>>,
    /// The followers of Cloud on the host.
    cloud: Mutex<Vec<Follower<Cloud>>>,
    /// The followers of each move to the host being received.
    receptions: Mutex<HashMap<MoveId, Vec<Follower<Reception>>>>,
    watches: Watches,
    next: AtomicU64,
    /// The id the next follower gets.
    followers: AtomicU64,
    /// The worktrees' environments followed.
    pub environments: EnvironmentFollows,
    /// The worktrees' checkouts followed.
    pub checkouts: CheckoutFollows,
}

/// A project's watch.
struct Watch {
    /// Tells this watch from a later one of the same project.
    id: u64,
    followers: Vec<Follower<Listing>>,
    wake: Sender<Wake>,
}

/// What wakes a watch's thread.
enum Wake {
    /// Something changed in the project's git folders: the repository's `config` too, when
    /// `config`.
    Changed { config: bool },
    /// The service changed the list itself: list again now.
    Look,
    /// The watch ended.
    Stop,
}

impl Follows {
    /// A new follower, and the states it's sent, which its stream takes.
    pub fn follower<T>(&self) -> (Follower<T>, mpsc::Receiver<T>) {
        let (states, sent) = mpsc::channel(FOLLOW_AHEAD);
        let id = self.followers.fetch_add(1, Ordering::Relaxed);
        (Follower { id, states }, sent)
    }

    /// Follows the host's projects for `follower`, and lists them as `store` keeps them. The
    /// caller holds the store's lock, which every change to them is made and sent under, so no
    /// change between the two goes unsent.
    pub fn follow_projects(&self, store: &Store, follower: Follower<Projects>) -> Projects {
        self.projects.lock().push(follower);
        wire::projects(store.projects())
    }

    /// Sends the host's projects as `store` keeps them, just changed, to every follower of them,
    /// and lets go of those no longer following. The caller holds the store's lock, so the lists
    /// go out in the order the store took them.
    pub fn tell_projects(&self, store: &Store) {
        let projects = wire::projects(store.projects());
        (self.projects.lock()).retain(|follower| follower.send(projects.clone()));
    }

    /// Follows Cloud on the host for `follower`, and says it `now`. The caller holds the lock
    /// Cloud on the host is kept under, which every change to it is made and sent under, so no
    /// change between the two goes unsent.
    pub fn follow_cloud(&self, now: &Cloud, follower: Follower<Cloud>) -> Cloud {
        self.cloud.lock().push(follower);
        now.clone()
    }

    /// Sends Cloud on the host `now`, just changed, to every follower of it, and lets go of those
    /// no longer following. The caller holds the lock it's kept under.
    pub fn tell_cloud(&self, now: &Cloud) {
        (self.cloud.lock()).retain(|follower| follower.send(now.clone()));
    }

    /// Follows how receiving the move `id` stands for `follower`. The caller holds the lock the
    /// moves to the host are received under, which every change to how it stands is told under,
    /// and says how it stands now, so no change between the two goes untold.
    pub fn follow_reception(&self, id: &MoveId, follower: Follower<Reception>) {
        self.receptions.lock().entry(id.clone()).or_default().push(follower);
    }

    /// Tells how receiving the move `id` stands now to every follower of it, and lets go of those
    /// no longer following. The caller holds the lock the moves to the host are received under.
    pub fn tell_reception(&self, id: &MoveId, now: &Reception) {
        let mut receptions = self.receptions.lock();
        if let Some(followers) = receptions.get_mut(id) {
            followers.retain(|follower| follower.send(now.clone()));
            if followers.is_empty() {
                receptions.remove(id);
            }
        }
    }

    /// Tells how receiving the move `id` ended to every follower of it, and lets go of them all,
    /// which ends their streams. The caller holds the lock the moves to the host are received
    /// under.
    pub fn end_reception(&self, id: &MoveId, ended: &Reception) {
        for follower in self.receptions.lock().remove(id).unwrap_or_default() {
            follower.send(ended.clone());
        }
    }

    /// Follows `project` for `follower`, and lists its worktrees: after the watch is armed, so
    /// no change between the two goes unsent.
    pub fn follow(
        &self,
        service: &Arc<Service>,
        project: &Path,
        follower: Follower<Listing>,
    ) -> Result<Listing, Failure> {
        let id = follower.id;
        let mut watches = self.watches.lock();
        if let Some(watch) = watches.get_mut(project) {
            watch.followers.push(follower);
            drop(watches);
            return service
                .list(project)
                .inspect_err(|_| self.unsubscribe(project, id));
        }
        let (wake, woken) = crossbeam_channel::unbounded();
        let armed = Armed::new(project, wake.clone())?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        watches.insert(
            project.to_owned(),
            Watch {
                id,
                followers: vec![follower],
                wake,
            },
        );
        drop(watches);
        let listing = service
            .list(project)
            .inspect_err(|_| self.end_project(project))?;
        let following = Following {
            service: Arc::clone(service),
            watches: Arc::clone(&self.watches),
            project: project.to_owned(),
            id,
            armed,
            woken,
            last: listing.clone(),
        };
        let started = std::thread::Builder::new()
            .name("workspace-follow".into())
            .spawn(move || following.run());
        if let Err(error) = started {
            self.end_project(project);
            return Err(Failure::new(
                Code::Internal,
                format!("Couldn't follow {}: {error}", project.display()),
            ));
        }
        Ok(listing)
    }

    /// Has `project`'s followers sent its list now, which the service just changed.
    pub fn changed(&self, project: &Path) {
        if let Some(watch) = self.watches.lock().get(project) {
            let _ = watch.wake.send(Wake::Look);
        }
    }

    /// Ends every follow of `project`.
    pub fn end_project(&self, project: &Path) {
        self.checkouts.end_project(project);
        if let Some(watch) = self.watches.lock().remove(project) {
            let _ = watch.wake.send(Wake::Stop);
        }
    }

    /// Ends the follow of the follower `id`, whose stream was let go.
    pub fn forget(&self, id: u64) {
        (self.projects.lock()).retain(|known| known.id != id);
        (self.cloud.lock()).retain(|known| known.id != id);
        let mut receptions = self.receptions.lock();
        for followers in receptions.values_mut() {
            followers.retain(|known| known.id != id);
        }
        receptions.retain(|_, followers| !followers.is_empty());
        drop(receptions);
        self.environments.forget(id);
        self.checkouts.forget(id);
        let mut watches = self.watches.lock();
        for watch in watches.values_mut() {
            watch.followers.retain(|known| known.id != id);
        }
        end_unfollowed(&mut watches);
    }

    fn unsubscribe(&self, project: &Path, id: u64) {
        let mut watches = self.watches.lock();
        if let Some(watch) = watches.get_mut(project) {
            watch.followers.retain(|known| known.id != id);
        }
        end_unfollowed(&mut watches);
    }
}

/// Ends the watches no one follows any more.
fn end_unfollowed(watches: &mut HashMap<PathBuf, Watch>) {
    watches.retain(|_, watch| {
        let followed = !watch.followers.is_empty();
        if !followed {
            let _ = watch.wake.send(Wake::Stop);
        }
        followed
    });
}

/// A watch's thread: what it watches, and the list it sent last.
struct Following {
    service: Arc<Service>,
    watches: Watches,
    project: PathBuf,
    id: u64,
    armed: Armed,
    woken: Receiver<Wake>,
    last: Listing,
}

impl Following {
    fn run(mut self) {
        loop {
            match self.woken.recv() {
                Ok(Wake::Stop) | Err(_) => return,
                Ok(Wake::Look) => {}
                Ok(Wake::Changed { config }) => match self.settle(config) {
                    Some(true) => self.service.rekey(&self.project),
                    Some(false) => {}
                    None => return,
                },
            }
            self.look();
        }
    }

    /// Waits for a burst of changes to end, the first of which changed the repository's
    /// `config` when `config`: whether any did, or `None` when the watch was ended meanwhile.
    fn settle(&self, mut config: bool) -> Option<bool> {
        let until = Instant::now() + MOST_SETTLE;
        loop {
            match self.woken.recv_timeout(SETTLE) {
                Ok(Wake::Stop) | Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => return Some(config),
                Ok(Wake::Changed { config: changed }) => config |= changed,
                Ok(Wake::Look) => {}
            }
            if Instant::now() >= until {
                return Some(config);
            }
        }
    }

    /// Watches the project's git folders as they are now, lists the worktrees again, and sends
    /// the list if it changed. The folders are watched before the list is read, so whatever git
    /// writes in a new worktree's folders after the list was read wakes this again.
    fn look(&mut self) {
        self.armed.rewatch(&self.project);
        let listing = match self.service.list(&self.project) {
            Ok(listing) => listing,
            Err(failure) => {
                log::warn!("couldn't list {}: {failure}", self.project.display());
                return;
            }
        };
        if listing == self.last {
            return;
        }
        self.tell(&listing);
        self.last = listing;
    }

    /// Sends `listing` to every follower, and lets go of those no longer following.
    fn tell(&self, listing: &Listing) {
        let mine = |watch: &&mut Watch| watch.id == self.id;
        let followers = (self.watches.lock().get_mut(&self.project))
            .filter(mine)
            .map(|watch| watch.followers.clone())
            .unwrap_or_default();
        let gone: Vec<u64> = (followers.iter())
            .filter(|follower| !follower.send(listing.clone()))
            .map(|follower| follower.id)
            .collect();
        if gone.is_empty() {
            return;
        }
        let mut watches = self.watches.lock();
        if let Some(watch) = watches.get_mut(&self.project).filter(mine) {
            watch.followers.retain(|known| !gone.contains(&known.id));
        }
        end_unfollowed(&mut watches);
    }
}

/// The watcher of a project's git folders, and the folders it watches.
struct Armed {
    watcher: RecommendedWatcher,
    dirs: Vec<PathBuf>,
}

impl Armed {
    /// Watches `project`'s git folders, waking `wake` on each change there, and saying whether
    /// it was to the repository's `config`, in the first of them; a change the watcher couldn't
    /// say may have been. Reads only, which listing does itself, change nothing and wake
    /// nothing. The folders are this machine's, which its watcher follows: a container's
    /// repository has a watcher of its own there.
    fn new(project: &Path, wake: Sender<Wake>) -> Result<Armed, Failure> {
        let dirs = (Repo::open(&Place::Here, project).and_then(|repo| repo.metadata_dirs()))
            .map_err(wire::git)?;
        let config = dirs.first().map(|common| common.join("config"));
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let reading = matches!(&event, Ok(event) if matches!(event.kind, EventKind::Access(_)));
            if !reading {
                let config = event.map_or(true, |event| {
                    (event.paths.iter()).any(|path| Some(path) == config.as_ref())
                });
                let _ = wake.send(Wake::Changed { config });
            }
        })
        .map_err(|error| {
            Failure::new(
                Code::Internal,
                format!("Couldn't follow {}: {error}", project.display()),
            )
        })?;
        let mut armed = Armed {
            watcher,
            dirs: Vec::new(),
        };
        armed.watch(dirs);
        Ok(armed)
    }

    /// Watches `project`'s git folders as they are now: a new worktree's too, and no longer
    /// one removed.
    fn rewatch(&mut self, project: &Path) {
        match Repo::open(&Place::Here, project).and_then(|repo| repo.metadata_dirs()) {
            Ok(dirs) => self.watch(dirs),
            Err(error) => log::warn!("couldn't find {}'s git folders: {error}", project.display()),
        }
    }

    fn watch(&mut self, dirs: Vec<PathBuf>) {
        for gone in self.dirs.iter().filter(|dir| !dirs.contains(dir)) {
            let _ = self.watcher.unwatch(gone);
        }
        let mut watched = Vec::with_capacity(dirs.len());
        for dir in dirs {
            if self.dirs.contains(&dir) {
                watched.push(dir);
                continue;
            }
            match self.watcher.watch(&dir, RecursiveMode::NonRecursive) {
                Ok(()) => watched.push(dir),
                Err(error) => log::warn!("couldn't watch {}: {error}", dir.display()),
            }
        }
        self.dirs = watched;
    }
}
