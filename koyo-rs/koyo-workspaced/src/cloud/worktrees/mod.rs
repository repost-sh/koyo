//! Worktrees in containers on a server (`docs/cloud.md` 3.2, 3.5): every new worktree on a Linux
//! host, a server, is a container of its own, copied from the project's environment for its
//! `.koyo/`, its checkout on its branch in the container's own repository.
//!
//! Before a new one is answered, with Cloud ready on the server, the service checks its base has
//! an environment, unless it's the worktree that environment is set up in (`docs/cloud.md` 4.2,
//! [`Purpose`]), and that its branch is neither another of the project's containers' nor
//! being made for one, nor, for a new branch, one the server's repository has; names its
//! container (`name`); and keeps its making in the store, which a thread of its own then carries
//! out step by step (`make`), each step said on the worktree's listing (`list`). A step that
//! fails says why, and **Try Again** takes it from there; a making the service's restart cut
//! short is said to have failed so. Each step's work is its own module's: the container's
//! devices (`devices`), its checkout (`checkout`), Koyo's files in it (`setup`), the server
//! copy's synced harness files (`synced`), and what runs each time it starts (`start`).
//!
//! Once made, a keeper keeps it running (`keeper`), runs its start sequence again after each
//! start Koyo didn't make, as the server's boot, and follows its git, fetching its branches into
//! the server's repository (`branches`). **Restart Container** stops and starts it (`restart`),
//! and removing the worktree removes it with its container, what a making that failed left too
//! (`removal`). A worktree that moves into Cloud arrives in a container of its own the same way
//! (`crate::moves`), `install` due at its keeper's first start; one that moves out leaves its
//! container parked, stopped (`park`). The branches the server's worktrees hold, a worktree's
//! copy among its containers, and the checkout a move leaves, are found in `copies`.

mod branches;
mod checkout;
mod copies;
pub mod devices;
pub mod keeper;
mod list;
mod make;
pub mod name;
mod paced;
mod park;
mod removal;
mod restart;
pub mod setup;
pub mod start;
mod synced;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_git::{NewWorktree, Ref};
use koyo_workspace_control::{
    Code, ContainerFailure, ContainerState, Created, Failure, FetchId, Head, Identity, Key,
    Readiness, Start, Worktree, WorktreeId,
};
use parking_lot::Mutex;

pub use self::checkout::{own_repository, remove_own};
pub(crate) use self::copies::{Checkout, ContainerCopy};
pub(crate) use self::make::Copied;
pub(crate) use self::removal::InContainer;
pub use self::synced::SPLICE;
use super::prepare::WORKTREES;
use crate::service::{Service, no_git, stored};
use crate::store::{Making, Stage, minted};
use paced::Paces;
use crate::wire;

/// The key a worktree's container keeps the key of its project under, as JSON.
pub const PROJECT_KEY: &str = "user.koyo.project";
/// The key a worktree's container keeps its worktree's id under.
pub const WORKTREE_ID: &str = "user.koyo.worktree";
/// The key a worktree's container keeps what its worktree is called under, which the container
/// is named after, as a checkout's folder is on a host, and a move of it names its checkout on
/// another host after: from its making, the name it was given, as a folder takes it, and from an
/// arrival, what the move said it's called.
pub const CALLED: &str = "user.koyo.called";
/// The key that says whether the server's boot starts a container: a current worktree's does, a
/// parked one's doesn't.
pub const AUTOSTART: &str = "boot.autostart";
/// The key a container keeps, [`DUE`], while `install` is to run at its keeper's next start: a
/// container a move made, until `install` succeeds there.
pub const INSTALL: &str = "user.koyo.install";
/// What [`INSTALL`] says while `install` is due.
pub const DUE: &str = "due";

/// The makings whose thread runs now, and the lock new ones, and the containers moves arrive in,
/// are named and kept under, so two asked for at once never take one name or one branch.
#[derive(Debug, Default)]
pub struct Makings {
    running: Mutex<HashSet<WorktreeId>>,
    /// How the step each making under way is at goes.
    paces: Paces,
    pub(crate) naming: Mutex<()>,
}

/// What a new worktree in a container is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Work on the project, in the environment its base has.
    Work,
    /// Setting the project's environment up (`docs/cloud.md` 4.2): its base may have none, and
    /// its container is then copied from the project's empty environment.
    Environment,
}

/// A new worktree in a container, as asked for, its base kept in the host's repository of its
/// project under the ref of the fetch `fetch`, at `tip`.
pub struct Asked {
    pub worktree: WorktreeId,
    pub project: PathBuf,
    pub key: Key,
    pub name: String,
    pub start: Start,
    pub fetch: FetchId,
    pub tip: String,
    /// Whether ignored files came along, into the making's own repository.
    pub files: bool,
    pub identity: Option<Identity>,
    pub purpose: Purpose,
}

/// Whether new worktrees on this host are each made in a container: on Linux, a server
/// (`docs/cloud.md` C2, C3).
pub fn in_containers() -> bool {
    cfg!(target_os = "linux")
}

/// The ref a new worktree starts from.
pub fn base_of(start: &Start) -> Ref {
    match start {
        Start::NewBranch { base, .. } => wire::from_ref(base.clone()),
        Start::Existing { branch } => wire::from_ref(branch.clone()),
    }
}

/// What the project's key is kept as in its worktrees' containers: its kind, then what it says.
pub fn key_value(key: &Key) -> String {
    match key {
        Key::Remote { remote } => format!("remote:{remote}"),
        Key::Minted { id } => format!("minted:{id}"),
    }
}

impl Service {
    /// Refused unless Cloud on the server is ready, saying why not.
    pub(crate) fn ready_for_containers(&self) -> Result<(), Failure> {
        match self.cloud().readiness {
            Readiness::Ready => Ok(()),
            readiness => Err(Failure::new(
                Code::Refused,
                readiness.sentence(&self.host.name),
            )),
        }
    }

    /// Makes the worktree `name` of `project` from `start`: in a container of its own on a
    /// server, else in the host's worktrees folder.
    pub(crate) fn create_worktree(
        self: &Arc<Self>,
        project: &Path,
        name: String,
        start: Start,
    ) -> Result<Created, Failure> {
        if in_containers() {
            if koyo_git::version().is_none() {
                return Err(no_git());
            }
            return self.create_container(project, name, start, Purpose::Work);
        }
        self.create(project, name, start, None)
    }

    /// Makes the worktree `name` of `project` from `start` in a container of its own, for
    /// `purpose`, its base this host's own: `worktrees.create` on a server.
    pub(crate) fn create_container(
        self: &Arc<Self>,
        project: &Path,
        name: String,
        start: Start,
        purpose: Purpose,
    ) -> Result<Created, Failure> {
        self.listed(project)?;
        self.ready_for_containers()?;
        let repo = self.open(project)?;
        let key = self.store.lock().key(project).cloned();
        let key = key.ok_or_else(|| crate::service::not_listed(project))?;
        let fetch = FetchId(minted());
        let tip = repo.keep_base(&base_of(&start), &fetch.0).map_err(wire::git)?;
        let asked = Asked {
            worktree: WorktreeId(minted()),
            project: project.to_owned(),
            key,
            name,
            start,
            fetch: fetch.clone(),
            tip,
            files: false,
            identity: None,
            purpose,
        };
        let made = self.make_container(asked);
        if made.is_err()
            && let Err(error) = repo.forget_base(&fetch.0)
        {
            log::warn!("couldn't let go of a new worktree's base: {}", error.message);
        }
        Ok(Created { worktree: made? })
    }

    /// Begins making the worktree `asked` describes in a container of its own: once its base is
    /// found to have an environment, unless it's made to set that up, its steps planned from it
    /// (`make::plan`), its branch to be free and its container named, its making is kept, at the
    /// environment's making when the server has none for its `.koyo/` yet, and carried out on a
    /// thread of its own. The worktree as it's listed now.
    pub(crate) fn make_container(self: &Arc<Self>, asked: Asked) -> Result<Worktree, Failure> {
        let repo = self.open(&asked.project)?;
        let new = self.new_worktree(&asked.name, &asked.start);
        let slug = new.slug();
        if slug.is_empty() {
            return Err(Failure::new(Code::Invalid, "Give the worktree a name."));
        }
        let environment = repo.environment_at(&asked.tip).map_err(wire::git)?;
        if asked.purpose == Purpose::Work && environment.is_none() {
            let base = base_of(&asked.start);
            return Err(Failure::new(
                Code::Refused,
                format!("{base} has no .koyo/ environment."),
            ));
        }
        let plan = make::plan(environment.as_ref())?;
        let branch = new.branch();
        let naming = self.cloud.makings.naming.lock();
        self.branch_free(&asked, &repo, &branch)?;
        let name = self.container_name(&asked.project, &asked.key, &slug)?;
        let stage = self.first_stage(&repo, (&asked.project, &asked.key), &asked.tip)?;
        let making = Making {
            worktree: asked.worktree,
            project: asked.project,
            key: asked.key,
            name,
            called: asked.name,
            start: asked.start,
            branch,
            fetch: asked.fetch,
            tip: asked.tip,
            files: asked.files,
            identity: asked.identity,
            environment: None,
            stage,
            failed: None,
        };
        self.store
            .lock()
            .keep_making(making.clone())
            .map_err(|error| stored(&error))?;
        drop(naming);
        self.carry_out(&making.worktree, plan)?;
        self.follows.changed(&making.project);
        Ok(self.making_listed(&making))
    }

    /// A new worktree in a container called `called`, from `start`, its checkout in the work
    /// folder.
    fn new_worktree(&self, called: &str, start: &Start) -> NewWorktree {
        NewWorktree {
            name: called.to_owned(),
            start: wire::start(start.clone()),
            parent: PathBuf::from(&self.cloud.layout.work),
        }
    }

    /// Refused when `branch` is the branch of another of the project's containers, current or
    /// parked, or of one being made or arriving, or, for a new branch, one the host's repository
    /// `repo` has.
    fn branch_free(&self, asked: &Asked, repo: &koyo_git::Repo, branch: &str) -> Result<(), Failure> {
        let heads = self.heads(&asked.key, &asked.worktree)?;
        if heads.iter().any(|head| head == branch) {
            let host = &self.host.name;
            return Err(Failure::new(
                Code::Refused,
                format!("{host} has {branch} in another worktree."),
            ));
        }
        let new = matches!(asked.start, Start::NewBranch { .. });
        let local = Ref::Local(branch.to_owned());
        if new && repo.tip(&local).map_err(wire::git)?.is_some() {
            return Err(Failure::new(
                Code::Git,
                format!("A branch named “{branch}” already exists."),
            ));
        }
        Ok(())
    }

    /// A name for a container of a worktree called `slug` of the project at `project`, known by
    /// `key`, that no container on the server, no making and no move arriving here has.
    pub(crate) fn container_name(
        &self,
        project: &Path,
        key: &Key,
        slug: &str,
    ) -> Result<String, Failure> {
        let instances = self.cloud.client(WORKTREES).instances().map_err(|error| {
            Failure::new(Code::Internal, format!("Couldn't list the containers: {error}"))
        })?;
        let mut taken: HashSet<String> =
            (instances.into_iter()).map(|instance| instance.name).collect();
        let store = self.store.lock();
        taken.extend(store.makings().iter().map(|making| making.name.clone()));
        let arriving = (store.arriving().iter()).filter_map(|arriving| arriving.folder.file_name());
        taken.extend(arriving.map(|name| name.to_string_lossy().into_owned()));
        drop(store);
        let project = wire::name(project, key);
        name::name(&project, slug, &|name| taken.contains(name)).ok_or_else(|| {
            Failure::new(Code::Internal, format!("Every name like “{project}-{slug}” is taken."))
        })
    }

    /// Takes the making of the worktree `worktree` of `project` from the step that failed, its
    /// steps planned again from the commit it's made from (`make::plan`); or, for one made whose
    /// start failed, runs its start sequence again.
    pub(crate) fn try_container_again(
        self: &Arc<Self>,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(), Failure> {
        self.listed(project)?;
        let mut store = self.store.lock();
        let making = (store.makings().iter())
            .find(|making| making.worktree == *worktree && making.project == project)
            .cloned();
        let Some(making) = making else {
            drop(store);
            let kept = self.cloud.keepers.of(project, worktree);
            if kept.is_some_and(|kept| kept.start_again()) {
                self.follows.changed(project);
                return Ok(());
            }
            return Err(Failure::new(
                Code::NotFound,
                format!("No container of {worktree} is being made."),
            ));
        };
        if making.failed.is_none() || self.cloud.makings.running.lock().contains(worktree) {
            return Err(Failure::new(Code::Refused, "Its container is being made."));
        }
        let environment = self.open(project)?.environment_at(&making.tip).map_err(wire::git)?;
        let plan = make::plan(environment.as_ref())?;
        store
            .keep_making(Making {
                failed: None,
                ..making
            })
            .map_err(|error| stored(&error))?;
        drop(store);
        self.carry_out(worktree, plan)?;
        self.follows.changed(project);
        Ok(())
    }

    /// Says each making the store kept from before the service started, which nothing carries
    /// out now, failed at its step: the restart cut it short.
    pub(crate) fn cut_short(&self) -> std::io::Result<()> {
        let mut store = self.store.lock();
        let cut: Vec<Making> = (store.makings().iter())
            .filter(|making| making.failed.is_none())
            .cloned()
            .collect();
        for making in cut {
            let why = format!("Koyo on {} restarted while making it.", self.host.name);
            store.keep_making(Making {
                failed: Some(ContainerFailure::Koyo { why }),
                ..making
            })?;
        }
        Ok(())
    }

    /// Carries out the making of `worktree`, whose steps after its container's are `plan`, on a
    /// thread of its own, from its step.
    fn carry_out(self: &Arc<Self>, worktree: &WorktreeId, plan: Vec<Stage>) -> Result<(), Failure> {
        self.cloud.makings.running.lock().insert(worktree.clone());
        self.cloud.makings.paces.planned(worktree, plan.clone());
        let service = Arc::clone(self);
        let id = worktree.clone();
        let started = std::thread::Builder::new()
            .name("workspace-making".into())
            .spawn(move || make::run(&service, &id, &plan));
        started.map(drop).map_err(|error| {
            self.cloud.makings.running.lock().remove(worktree);
            self.cloud.makings.paces.forget(worktree);
            Failure::new(Code::Internal, format!("Couldn't make the container: {error}"))
        })
    }

    /// The worktree `making` makes, as it's listed while it's made.
    pub(crate) fn making_listed(&self, making: &Making) -> Worktree {
        let step = making.stage.said();
        let container = match &making.failed {
            Some(failure) => ContainerState::Failed {
                step,
                failure: failure.clone(),
            },
            None => ContainerState::Working {
                step,
                pace: self.making_pace(making),
            },
        };
        Worktree {
            id: making.worktree.clone(),
            path: Path::new(&self.cloud.layout.work).join(&making.name),
            head: Head::Branch(making.branch.clone()),
            main: false,
            moves: 0,
            moving: None,
            container: Some(container),
        }
    }
}
