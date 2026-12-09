//! Removing a worktree in a container on a server (`worktrees.inspect`, `worktrees.remove`,
//! `docs/cloud.md` 3.2, claim 8), which `service::removal` hands here for a worktree that is one.
//!
//! A made one's branches are fetched into the server's repository first (`branches`), with the
//! commit it has checked out held there, its container started for it if it stopped: what
//! removing it would lose is what its checkout has, read in the container, and the commits of
//! its branch nothing else the server's repository keeps holds, counted there. Removing it is
//! held to what the caller was shown, which is fetched and counted again just before; then what
//! runs in it stops and its chats are forgotten, its keeper stands aside, its container goes,
//! stopped first (kept running again when it can't), and, when asked, its branch, where the
//! server's repository keeps it, as long as it still points where it did; every other branch of
//! it stays there. Its parked copies on other hosts are owed their removal, as a host's are.
//!
//! One whose making failed loses nothing of the person's: removing it, refused while a step of
//! it runs, removes what the making left, its container, its own repository and its base's refs,
//! and the making with them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_git::{Place, Repo};
use koyo_workspace_control::{
    Code, Failure, Inspected, Loss, Removed, Start, WorktreeId,
};

use super::checkout::{own_repository, remove_own};
use super::list::no_incus;
use super::{PROJECT_KEY, WORKTREE_ID, in_containers, key_value};
use crate::cloud::exec::container;
use crate::cloud::prepare::WORKTREES;
use crate::cloud::run;
use crate::moves::parked_hosts;
use crate::service::{Service, stored};
use crate::store::Making;
use crate::wire;

/// A worktree in a container on the server.
pub(crate) enum InContainer {
    /// Made: its container's name.
    Made(String),
    Making(Box<Making>),
}

impl Service {
    /// The worktree `worktree` of `project`, if it's in a container on the server: made, or
    /// being made.
    pub(crate) fn in_container(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Option<InContainer>, Failure> {
        if !in_containers() {
            return Ok(None);
        }
        let (making, key) = {
            let store = self.store.lock();
            let making = (store.makings().iter())
                .find(|making| making.worktree == *worktree && making.project == project)
                .cloned();
            (making, store.key(project).cloned())
        };
        if let Some(making) = making {
            return Ok(Some(InContainer::Making(Box::new(making))));
        }
        let Some(key) = key else {
            return Ok(None);
        };
        let instances = match self.cloud.client(WORKTREES).instances() {
            Ok(instances) => instances,
            Err(error) if no_incus(&error) => return Ok(None),
            Err(error) => return Err(internal(&format!("Couldn't list the containers: {error}"))),
        };
        let value = key_value(&key);
        let made = instances.into_iter().find(|instance| {
            instance.config.get(WORKTREE_ID) == Some(&worktree.0)
                && instance.config.get(PROJECT_KEY) == Some(&value)
        });
        Ok(made.map(|instance| InContainer::Made(instance.name)))
    }

    /// What removing the worktree `worktree` of `project`, `which` is in a container, would
    /// lose, and what runs in it.
    pub(crate) fn inspect_in_container(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        which: &InContainer,
    ) -> Result<Inspected, Failure> {
        let (loss, path) = match which {
            InContainer::Made(name) => {
                let (loss, _) = self.counted(project, worktree, name)?;
                (loss, self.folder_of(name))
            }
            InContainer::Making(making) => (made_nothing(making), self.folder_of(&making.name)),
        };
        Ok(Inspected {
            loss: wire::loss(loss),
            terminals: self.terminals.running_in(&path)?,
        })
    }

    /// Removes the worktree `worktree` of `project`, `which` is in a container, and its branch
    /// when `delete_branch`, unless that would lose more than `shown`.
    pub(crate) fn remove_in_container(
        self: &Arc<Self>,
        project: &Path,
        worktree: &WorktreeId,
        which: InContainer,
        (shown, delete_branch): (Loss, bool),
    ) -> Result<Removed, Failure> {
        let name = match which {
            InContainer::Made(name) => name,
            InContainer::Making(making) => return self.remove_making(&making),
        };
        self.not_moving(worktree)?;
        let shown = wire::shown(shown);
        let (now, as_itself) = self.counted(project, worktree, &name)?;
        if now.exceeds(&shown) {
            return Err(Failure::new(
                Code::Refused,
                "The worktree changed since you were asked. Look again before deleting it.",
            ));
        }
        let path = self.folder_of(&name);
        self.terminals.stop_in(&path)?;
        self.agents.forget(&path)?;
        self.cloud.keepers.stand_aside(&name);
        let parked = parked_hosts(self, &path)?;
        let client = self.cloud.client(WORKTREES);
        if let Err(error) = run::remove(&client, &name) {
            self.keep_container(&name, project, worktree);
            return Err(internal(&format!("Couldn't remove the container {name}: {error}")));
        }
        let server = self.open(project)?;
        let kept = match &shown.head {
            koyo_git::Head::Branch(branch) if delete_branch => {
                (server.delete_kept(&worktree.0, branch, as_itself, &shown.tip)).err()
            }
            _ => None,
        };
        self.follows.changed(project);
        let key = self.store.lock().key(project).cloned();
        if let Some(key) = key {
            self.owe_removal((key, worktree.clone()), delete_branch, parked);
        }
        Ok(Removed {
            branch_kept: kept.map(|error| error.message),
        })
    }

    /// What removing the worktree `worktree` of `project`, in the container `name`, would lose
    /// now, its branches fetched into the server's repository first, the container started for
    /// it if it stopped; and whether its branch is kept there as itself.
    fn counted(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        name: &str,
    ) -> Result<(koyo_git::Loss, bool), Failure> {
        self.boot(name).map_err(|error| internal(&error))?;
        let as_itself = (self.keep_branches(project, worktree, name, true))
            .map_err(|error| Failure::new(Code::Git, error))?
            .is_some();
        let server = self.open(project)?;
        let client = self.cloud.client(WORKTREES);
        let counted = container(&client, &self.cloud.layout, name)
            .map_err(|error| internal(&error))
            .and_then(|container| {
                let place = Place::Container(container);
                let own = Repo::open(&place, Path::new(&self.cloud.layout.repository()))
                    .map_err(wire::git)?;
                let checkout = self.checkout_of(name);
                (own.inspect_kept_removal(Path::new(&checkout), &server, &worktree.0, as_itself))
                    .map_err(wire::git)
            });
        let forgotten = server.forget_held(&worktree.0).map_err(wire::git);
        let loss = counted?;
        forgotten?;
        Ok((loss, as_itself))
    }

    /// Removes what the failed making `making` left: its container, its own repository, its
    /// base's refs in the server's repository, and the making. Refused while a step of it runs;
    /// the making is held as one meanwhile, so **Try Again** is refused until it's gone.
    fn remove_making(&self, making: &Making) -> Result<Removed, Failure> {
        {
            let _store = self.store.lock();
            if !self.cloud.makings.running.lock().insert(making.worktree.clone()) {
                return Err(Failure::new(Code::Refused, "Its container is being made."));
            }
        }
        let removed = self.remove_made_part(making);
        self.cloud.makings.running.lock().remove(&making.worktree);
        removed
    }

    /// Removes what the failed making `making` left, and the making.
    fn remove_made_part(&self, making: &Making) -> Result<Removed, Failure> {
        let path = self.folder_of(&making.name);
        self.terminals.stop_in(&path)?;
        let client = self.cloud.client(WORKTREES);
        (run::remove(&client, &making.name)).map_err(|error| {
            internal(&format!("Couldn't remove the container {}: {error}", making.name))
        })?;
        let own = own_repository(self.store.lock().dir(), &making.worktree);
        remove_own(&own)
            .map_err(|error| internal(&format!("Couldn't remove {}: {error}", own.display())))?;
        let server = self.open(&making.project)?;
        server.forget_base(&making.fetch.0).map_err(wire::git)?;
        self.store.lock().made(&making.worktree).map_err(|error| stored(&error))?;
        self.follows.changed(&making.project);
        Ok(Removed { branch_kept: None })
    }

    /// The folder of the checkout in the container `name`, as the host names it.
    pub(super) fn folder_of(&self, name: &str) -> PathBuf {
        Path::new(&self.cloud.layout.work).join(name)
    }
}

/// What removing a worktree whose making failed loses: nothing of the person's, its branch never
/// having left the container.
fn made_nothing(making: &Making) -> koyo_git::Loss {
    koyo_git::Loss {
        head: koyo_git::Head::Branch(making.branch.clone()),
        tip: making.tip.clone(),
        changes: Vec::new(),
        ignored: Vec::new(),
        unmerged: 0,
        made_here: matches!(making.start, Start::NewBranch { .. }),
    }
}

fn internal(message: &str) -> Failure {
    Failure::new(Code::Internal, message)
}
