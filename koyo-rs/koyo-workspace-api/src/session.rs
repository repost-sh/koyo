//! A session with one host's workspace service, as the app and the phone keep one: a connection
//! made at the first call, and again at the first call after it ended (`Client::on`), whose
//! calls are the client's ([`Session::client`]). What's followed on it is followed for as long
//! as it lasts: the state now is the follow's answer, and each change after is told every
//! subscriber as it comes ([`Notice`]). When the connection ends, the subscribers are told
//! ([`Notice::Disconnected`]), and what was followed is followed no more until it's followed
//! again, on the next connection.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use koyo_rpc::channel::Pipe;
use parking_lot::Mutex;

use crate::client::{Client, ClientError, Following, REQUEST_TIMEOUT};
use crate::cloud::Cloud;
use crate::environment::Environment;
use crate::model::{Listing, Project, WorktreeId};

/// What a session tells its subscribers of what it follows, and of its connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// A project was added to the host's projects, which are followed, or removed: they are
    /// these now, in order.
    Projects(Vec<Project>),
    /// A followed project's worktrees changed.
    Worktrees(Followed),
    /// Cloud on the host, which is followed, changed: it is this now.
    Cloud(Cloud),
    /// A followed worktree's environment, as soon as it's read, then each time it changes.
    Environment(Box<FollowedEnvironment>),
    /// The connection ended: nothing is followed any more until followed again.
    Disconnected,
}

/// A followed project's worktrees, as they are now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Followed {
    /// The project's main checkout.
    pub project: PathBuf,
    pub listing: Listing,
}

/// A followed worktree's environment, as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowedEnvironment {
    /// The main checkout of the worktree's project.
    pub project: PathBuf,
    pub worktree: WorktreeId,
    pub environment: Environment,
}

/// Makes a client of the service, connected now: how a session reaches it, each time it does.
type Connect = Box<dyn Fn() -> Result<Client, ClientError> + Send + Sync>;

/// What a follow hands each state it hears to, on gRPC's runtime: whether it takes more.
type Deliver<T> = Box<dyn FnMut(T) -> bool + Send>;

/// A session with one service. Calls may come from many threads at once.
pub struct Session {
    shared: Arc<Shared>,
}

/// What the session and the watch over each of its connections share.
struct Shared {
    connect: Connect,
    live: Mutex<Option<Arc<Live>>>,
    subscribers: Mutex<Vec<Sender<Notice>>>,
}

/// One connection, and what's followed on it.
struct Live {
    client: Client,
    follows: Mutex<HashMap<Follow, Following>>,
    /// Set once the connection or any follow on it has already queued teardown.
    ending: AtomicBool,
}

/// What a session follows on a connection, once at most.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Follow {
    Projects,
    Worktrees(PathBuf),
    Cloud,
    Environment(PathBuf, WorktreeId),
}

impl Session {
    /// A session with the service `connect` makes a client of each time it connects. Nothing
    /// connects until the first call.
    pub fn new(connect: impl Fn() -> Result<Client, ClientError> + Send + Sync + 'static) -> Self {
        Session {
            shared: Arc::new(Shared {
                connect: Box::new(connect),
                live: Mutex::new(None),
                subscribers: Mutex::default(),
            }),
        }
    }

    /// A session with the service at the other end of the pipes `connect` opens, its socket or a
    /// pipe to another machine's, as Koyo's `release`. Nothing connects until the first call.
    pub fn over<P: Into<Pipe>>(
        connect: impl Fn() -> io::Result<P> + Send + Sync + 'static,
        release: impl Into<String>,
    ) -> Self {
        let release = release.into();
        Session::new(move || {
            let pipe = connect().map_err(ClientError::Offline)?;
            Client::on(pipe, release.clone())
        })
    }

    /// The changes of what's followed, and word when the connection ends.
    pub fn subscribe(&self) -> Receiver<Notice> {
        let (tx, rx) = crossbeam_channel::unbounded();
        self.shared.subscribers.lock().push(tx);
        rx
    }

    /// The client of the connection now, connected now if none is open: every call of the
    /// service's is made on it, and blocks.
    pub fn client(&self) -> Result<Client, ClientError> {
        Ok(self.live()?.client.clone())
    }

    /// Lets go of the connection now, as when the service went: the calls waiting on it fail,
    /// what's followed on it is followed no more, the subscribers are told, and the next call
    /// connects again.
    pub fn disconnect(&self) {
        if self.shared.live.lock().take().is_some() {
            self.shared.tell(&Notice::Disconnected);
        }
    }

    /// The host's projects now, and [`Notice::Projects`] each time one is added or removed, by
    /// any client, for as long as this connection lasts. Removing a project drops its worktree
    /// follow on this connection cleanly so its stream ending doesn't look like a disconnect.
    pub fn follow_projects(&self) -> Result<Vec<Project>, ClientError> {
        let open = |client: &Client, deliver: Deliver<Vec<Project>>| client.projects_to(deliver);
        let shared = Arc::downgrade(&self.shared);
        let told = move |projects: Vec<Project>| {
            if let Some(shared) = shared.upgrade() {
                shared.prune_projects(&projects);
            }
            Notice::Projects(projects)
        };
        self.follow_now(Follow::Projects, open, Client::projects, told)
    }

    /// `project`'s worktrees now, and [`Notice::Worktrees`] each time they change, for as long
    /// as this connection lasts or until the project is removed.
    pub fn follow_worktrees(&self, project: &Path) -> Result<Listing, ClientError> {
        let open = |client: &Client, deliver: Deliver<Listing>| client.worktrees_to(project, deliver);
        let now = |client: &Client| client.worktrees(project);
        let followed = project.to_owned();
        let told = move |listing| {
            Notice::Worktrees(Followed {
                project: followed.clone(),
                listing,
            })
        };
        self.follow_now(Follow::Worktrees(project.to_owned()), open, now, told)
    }

    /// Cloud on the host now, and [`Notice::Cloud`] each time it changes, for as long as this
    /// connection lasts. The wire reads Cloud only as it's followed, so a follow of it under way
    /// is opened again for the state now.
    pub fn follow_cloud(&self) -> Result<Cloud, ClientError> {
        let open = |client: &Client, deliver: Deliver<Cloud>| client.cloud_to(deliver);
        let live = self.live()?;
        self.open(&live, Follow::Cloud, open, Notice::Cloud)
    }

    /// Follows the environment the checkout of the worktree `worktree` of `project` has:
    /// [`Notice::Environment`] with what it has as soon as it's read, then each time it or its
    /// save changes, for as long as this connection lasts.
    pub fn follow_environment(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(), ClientError> {
        let live = self.live()?;
        let shared = Arc::downgrade(&self.shared);
        let (followed, of) = (project.to_owned(), worktree.clone());
        let deliver = move |environment: Environment| {
            tell(&shared, || {
                Notice::Environment(Box::new(FollowedEnvironment {
                    project: followed.clone(),
                    worktree: of.clone(),
                    environment,
                }))
            })
        };
        let following = live.client.environment_to(project, worktree, deliver)?;
        watch_end(
            &self.shared,
            &live,
            following.ended(),
            "a workspace follow",
        )?;
        let follow = Follow::Environment(project.to_owned(), worktree.clone());
        live.follows.lock().insert(follow, following);
        Ok(())
    }

    /// What's followed as `follow` on the connection now: the state now, as `now` reads it in
    /// one call when it's followed already, else as the first state of the follow `open` opens,
    /// and each after told the subscribers as `told` words it.
    fn follow_now<T: Send + 'static>(
        &self,
        follow: Follow,
        open: impl FnOnce(&Client, Deliver<T>) -> Result<Following, ClientError>,
        now: impl FnOnce(&Client) -> Result<T, ClientError>,
        told: impl Fn(T) -> Notice + Send + 'static,
    ) -> Result<T, ClientError> {
        let live = self.live()?;
        let alive = (live.follows.lock().get(&follow)).is_some_and(|held| !held.is_ended());
        if alive {
            return now(&live.client);
        }
        self.open(&live, follow, open, told)
    }

    /// Opens what `open` follows on `live` as `follow`, in place of a follow of it under way:
    /// its first state, the state now, as its answer, and each after told the subscribers as
    /// `told` words it.
    fn open<T: Send + 'static>(
        &self,
        live: &Arc<Live>,
        follow: Follow,
        open: impl FnOnce(&Client, Deliver<T>) -> Result<Following, ClientError>,
        told: impl Fn(T) -> Notice + Send + 'static,
    ) -> Result<T, ClientError> {
        let (first, now) = crossbeam_channel::bounded(1);
        let mut first = Some(first);
        let shared = Arc::downgrade(&self.shared);
        let deliver = move |state: T| match first.take() {
            Some(first) => first.send(state).is_ok(),
            None => tell(&shared, || told(state)),
        };
        let following = open(&live.client, Box::new(deliver))?;
        let state = match now.recv_timeout(REQUEST_TIMEOUT) {
            Ok(state) => state,
            Err(RecvTimeoutError::Timeout) => return Err(ClientError::Timeout),
            Err(RecvTimeoutError::Disconnected) => return Err(ClientError::Closed),
        };
        watch_end(
            &self.shared,
            live,
            following.ended(),
            "a workspace follow",
        )?;
        live.follows.lock().insert(follow, following);
        Ok(state)
    }

    /// The connection now, made now if none is open: one that ended is let go first, which the
    /// subscribers are told, unless the watch over it told them already.
    fn live(&self) -> Result<Arc<Live>, ClientError> {
        let mut live = self.shared.live.lock();
        if let Some(now) = live.as_ref().filter(|now| !now.client.is_closed()) {
            return Ok(Arc::clone(now));
        }
        if live.take().is_some() {
            self.shared.tell(&Notice::Disconnected);
        }
        let client = (self.shared.connect)()?;
        let made = Arc::new(Live {
            client,
            follows: Mutex::default(),
            ending: AtomicBool::new(false),
        });
        let closed = made.client.closed();
        watch_end(
            &self.shared,
            &made,
            async move {
                closed.await;
                true
            },
            "a workspace connection",
        )?;
        *live = Some(Arc::clone(&made));
        Ok(made)
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

impl Shared {
    /// Tells every subscriber `notice`; one that let go is forgotten.
    fn tell(&self, notice: &Notice) {
        (self.subscribers.lock()).retain(|subscriber| subscriber.send(notice.clone()).is_ok());
    }

    /// Drops project-scoped follows for projects no longer in `projects` so removing a project
    /// ends its streams cleanly without triggering [`Notice::Disconnected`].
    fn prune_projects(&self, projects: &[Project]) {
        let Some(live) = self.live.lock().clone() else {
            return;
        };
        live.follows.lock().retain(|follow, _| match follow {
            Follow::Worktrees(path) | Follow::Environment(path, _) => {
                projects.iter().any(|project| project.path == *path)
            }
            _ => true,
        });
    }

    /// The connection `ended` ended: if it's the one now, it's let go, with what's followed on
    /// it, and the subscribers are told.
    fn ended(&self, ended: &Weak<Live>) {
        let mut live = self.live.lock();
        if live.as_ref().is_some_and(|now| Weak::ptr_eq(&Arc::downgrade(now), ended)) {
            *live = None;
            self.tell(&Notice::Disconnected);
        }
    }
}

/// Watches `when` on `live` (either the underlying transport closing or an active follow stream
/// ending on its own): if it resolves `true` while `live` hasn't already queued teardown, lets
/// `live` go so subscribers hear [`Notice::Disconnected`] and re-follow everything cleanly.
fn watch_end(
    shared: &Arc<Shared>,
    live: &Arc<Live>,
    when: impl Future<Output = bool> + Send + 'static,
    what: &'static str,
) -> Result<(), ClientError> {
    let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
    let (watched, shared) = (Arc::downgrade(live), Arc::downgrade(shared));
    runtime.spawn(async move {
        if !when.await {
            return;
        }
        let Some(live) = watched.upgrade() else {
            return;
        };
        if live.ending.swap(true, Ordering::AcqRel) {
            return;
        }
        drop(live);
        let ended = tokio::task::spawn_blocking(move || {
            if let Some(shared) = shared.upgrade() {
                shared.ended(&watched);
            }
        });
        if let Err(error) = ended.await {
            log::warn!("the end of {what} wasn't taken in: {error}");
        }
    });
    Ok(())
}

/// Tells the subscribers of the session `shared` is of what `notice` words, while it's kept:
/// whether it is.
fn tell(shared: &Weak<Shared>, notice: impl FnOnce() -> Notice) -> bool {
    let Some(shared) = shared.upgrade() else {
        return false;
    };
    shared.tell(&notice());
    true
}
