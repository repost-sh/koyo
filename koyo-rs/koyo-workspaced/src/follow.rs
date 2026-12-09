//! Following the host's projects (`projects.follow`), projects' worktrees (`worktrees.follow`)
//! and Cloud on the host (`cloud.follow`). The projects change only as a client adds or removes
//! one, and each change is sent to every connection that follows them as the store takes it. A
//! project's worktrees have one watch, shared by every connection that follows it, on the
//! folders whose changes can change its list (`Repo::metadata_dirs`). A burst of changes there
//! is let settle, the worktrees listed again, and the list sent to every follower when it
//! differs from the one sent last; when the repository's `config` was among them, the project's
//! key is read again first (`Service::rekey`). A watch ends when its last follower's connection
//! does, or the project is removed. Cloud on the host changes as its preparation goes, and each
//! change is sent to every connection that follows it as the service keeps it. A worktree's
//! environment, on a server, is followed as `cloud::environment::follow` says.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use koyo_git::{Place, Repo};
use koyo_workspace_control::{Cloud, Code, Failure, Followed, Listing, Projects, ServerFrame};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use parking_lot::Mutex;

use crate::cloud::environment::follow::EnvironmentFollows;
use crate::connection::Writer;
use crate::service::Service;
use crate::store::Store;
use crate::wire;

/// How long a project's git folders must be quiet before its worktrees are listed again, so a
/// git command's many writes list them once.
pub(crate) const SETTLE: Duration = Duration::from_millis(50);
/// The longest a burst is let settle before they're listed anyway.
pub(crate) const MOST_SETTLE: Duration = Duration::from_millis(500);

/// A connection that follows, and where its events go.
#[derive(Clone, Debug)]
pub struct Subscriber {
    pub connection: u64,
    pub writer: Arc<Writer>,
}

type Watches = Arc<Mutex<HashMap<PathBuf, Watch>>>;

/// What's followed: the host's projects, projects' worktrees, and Cloud on the host.
#[derive(Default)]
pub struct Follows {
    /// The connections that follow the host's projects.
    projects: Mutex<Vec<Subscriber>>,
    /// The connections that follow Cloud on the host.
    cloud: Mutex<Vec<Subscriber>>,
    watches: Watches,
    next: AtomicU64,
    /// The worktrees' environments followed.
    pub environments: EnvironmentFollows,
}

/// A project's watch.
struct Watch {
    /// Tells this watch from a later one of the same project.
    id: u64,
    subscribers: Vec<Subscriber>,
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
    /// Follows the host's projects for `subscriber`, and lists them as `store` keeps them. The
    /// caller holds the store's lock, which every change to them is made and sent under, so no
    /// change between the two goes unsent.
    pub fn follow_projects(&self, store: &Store, subscriber: Subscriber) -> Projects {
        let mut followers = self.projects.lock();
        followers.retain(|known| known.connection != subscriber.connection);
        followers.push(subscriber);
        wire::projects(store.projects())
    }

    /// Sends the host's projects as `store` keeps them, just changed, to every connection that
    /// follows them, and lets go of those whose connection is gone. The caller holds the store's
    /// lock, so the lists go out in the order the store took them; a connection that doesn't
    /// read holds it no longer than its write may wait.
    pub fn tell_projects(&self, store: &Store) {
        let frame = ServerFrame::Projects(wire::projects(store.projects()));
        (self.projects.lock()).retain(|follower| follower.writer.send(&frame).is_ok());
    }

    /// Follows Cloud on the host for `subscriber`, and says it `now`. The caller holds the lock
    /// Cloud on the host is kept under, which every change to it is made and sent under, so no
    /// change between the two goes unsent.
    pub fn follow_cloud(&self, now: &Cloud, subscriber: Subscriber) -> Cloud {
        let mut followers = self.cloud.lock();
        followers.retain(|known| known.connection != subscriber.connection);
        followers.push(subscriber);
        now.clone()
    }

    /// Sends Cloud on the host `now`, just changed, to every connection that follows it, and
    /// lets go of those whose connection is gone. The caller holds the lock it's kept under.
    pub fn tell_cloud(&self, now: &Cloud) {
        let frame = ServerFrame::Cloud(now.clone());
        (self.cloud.lock()).retain(|follower| follower.writer.send(&frame).is_ok());
    }

    /// Follows `project` for `subscriber`, and lists its worktrees: after the watch is armed,
    /// so no change between the two goes unsent.
    pub fn follow(
        &self,
        service: &Arc<Service>,
        project: &Path,
        subscriber: Subscriber,
    ) -> Result<Listing, Failure> {
        let connection = subscriber.connection;
        let mut watches = self.watches.lock();
        if let Some(watch) = watches.get_mut(project) {
            watch
                .subscribers
                .retain(|known| known.connection != connection);
            watch.subscribers.push(subscriber);
            drop(watches);
            return service
                .list(project)
                .inspect_err(|_| self.unsubscribe(project, connection));
        }
        let (wake, woken) = crossbeam_channel::unbounded();
        let armed = Armed::new(project, wake.clone())?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        watches.insert(
            project.to_owned(),
            Watch {
                id,
                subscribers: vec![subscriber],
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
        if let Some(watch) = self.watches.lock().remove(project) {
            let _ = watch.wake.send(Wake::Stop);
        }
    }

    /// Ends what the connection `connection` followed.
    pub fn forget(&self, connection: u64) {
        (self.projects.lock()).retain(|known| known.connection != connection);
        (self.cloud.lock()).retain(|known| known.connection != connection);
        self.environments.forget(connection);
        let mut watches = self.watches.lock();
        for watch in watches.values_mut() {
            watch
                .subscribers
                .retain(|known| known.connection != connection);
        }
        end_unfollowed(&mut watches);
    }

    fn unsubscribe(&self, project: &Path, connection: u64) {
        let mut watches = self.watches.lock();
        if let Some(watch) = watches.get_mut(project) {
            watch
                .subscribers
                .retain(|known| known.connection != connection);
        }
        end_unfollowed(&mut watches);
    }
}

/// Ends the watches no one follows any more.
fn end_unfollowed(watches: &mut HashMap<PathBuf, Watch>) {
    watches.retain(|_, watch| {
        let followed = !watch.subscribers.is_empty();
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

    /// Lists the worktrees again, watches what they now have, and sends the list if it changed.
    fn look(&mut self) {
        let listing = match self.service.list(&self.project) {
            Ok(listing) => listing,
            Err(failure) => {
                log::warn!("couldn't list {}: {failure}", self.project.display());
                return;
            }
        };
        self.armed.rewatch(&self.project);
        if listing == self.last {
            return;
        }
        self.last = listing.clone();
        self.tell(listing);
    }

    /// Sends `listing` to every follower, and lets go of those whose connection is gone.
    fn tell(&self, listing: Listing) {
        let mine = |watch: &&mut Watch| watch.id == self.id;
        let subscribers = (self.watches.lock().get_mut(&self.project))
            .filter(mine)
            .map(|watch| watch.subscribers.clone())
            .unwrap_or_default();
        let frame = ServerFrame::Worktrees(Followed {
            project: self.project.clone(),
            worktrees: listing.worktrees,
            user: listing.user,
        });
        let gone: Vec<u64> = (subscribers.iter())
            .filter(|subscriber| subscriber.writer.send(&frame).is_err())
            .map(|subscriber| subscriber.connection)
            .collect();
        if gone.is_empty() {
            return;
        }
        let mut watches = self.watches.lock();
        if let Some(watch) = watches.get_mut(&self.project).filter(mine) {
            watch
                .subscribers
                .retain(|known| !gone.contains(&known.connection));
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
