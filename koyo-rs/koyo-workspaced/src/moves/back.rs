//! A move back to a server where the worktree's copy is parked in a stopped container of its own
//! (`docs/cloud.md` 3.2, 3.6, claim 10, `docs/hosts.md` 4.5): the work lands in that copy. Nothing
//! is compared when the source asks, as a stopped container can't change; the comparison runs in
//! the container as the work arrives. Its steps, each kept before it's taken:
//!
//! - Send (5): the move's commits fetched into the server's repository of the project, no
//!   ignored files coming along.
//! - The container started, no keeper keeping it yet.
//! - Arrive (6): the move taken into the container's own repository from the server's, and the
//!   copy brought forward there, refused, changing nothing, when it changed since the work left.
//!
//! Turned over (9), the server's boot starts it again, and its keeper's start runs `start` but not
//! `install`, as its dependencies are still there. Settled whole, the move's refs go from both
//! repositories and the copy is parked no more; undone, the copy is put back as it was parked, the
//! move's refs go, and the container is stopped again, the boot not starting it.
//!
//! A copy parked in a container has its changes discarded in it (**Discard Its Changes**, 4.6),
//! the container started for it and stopped again; and it's removed with its container when the
//! worktree is removed where it's current, and its branch where the server's repository keeps it
//! when asked, as long as it still points where the container had it.

use std::path::PathBuf;

use koyo_git::{Ref, Repo};
use koyo_workspace_control::{Code, Failure, Key, WorktreeId};

use super::arrival::{container_named, halted};
use super::arrive::{Halt, Place};
use super::settle::{discarded, not_parked, put_back};
use crate::cloud::worktrees::ContainerCopy;
use crate::record::State;
use crate::service::Service;
use crate::store::{Arrive, Arriving};
use crate::wire;

/// A worktree's copy parked in a container on the server.
struct Parked {
    /// The container's name.
    name: String,
    /// Its checkout's folder, as the host names it.
    folder: PathBuf,
    /// The branch it was parked on.
    branch: String,
}

impl Service {
    /// Where a move of the worktree `worktree` of the project known by `key` lands on this
    /// server when a copy of it is parked here: in that copy, its commits fetched into the
    /// server's repository of the project. None when no copy of it is parked here.
    pub(super) fn parked_place(
        &self,
        key: &Key,
        worktree: &WorktreeId,
    ) -> Result<Option<Place>, Failure> {
        let Some(parked) = self.parked_container(key, worktree)? else {
            return Ok(None);
        };
        let (repo, _) = self.repositories(key).into_iter().next().ok_or_else(|| {
            let host = &self.host.name;
            let missing = format!("{host} has no repository of the project {worktree} is of.");
            Failure::new(Code::NotFound, missing)
        })?;
        Ok(Some(Place::Parked {
            repo,
            folder: parked.folder,
            parked_on: parked.branch,
        }))
    }

    /// Steps 5 and 6 of the move `arriving` back to the copy parked on the branch `parked_on` in
    /// a stopped container here, as the module says.
    pub(super) fn arrive_parked(
        &self,
        arriving: &mut Arriving,
        parked_on: &str,
    ) -> Result<(), Halt> {
        let coming = arriving.coming.clone();
        let name = container_named(arriving)?;
        let server = Repo::open(&koyo_git::Place::Here, &arriving.project)?;
        self.fetch(&server, &coming)?;
        arriving.step = Arrive::Container;
        self.keep(arriving)?;
        self.boot(&name).map_err(halted)?;
        let repo = self.container_repository(self.worktree_container(&name).map_err(halted)?)?;
        arriving.was = repo.tip(&Ref::Local(coming.branch.clone()))?;
        arriving.step = Arrive::Checkout;
        self.keep(arriving)?;
        repo.take_move(&arriving.project, &coming.id.0)?;
        let (copy, branch) = (&coming.worktree.0, &coming.branch);
        let snapshot = wire::snapshot(&coming.sent);
        let brought = repo.bring_forward(&arriving.folder, copy, parked_on, branch, &snapshot);
        if let Err(error) = brought {
            arriving.step = Arrive::Container;
            self.keep(arriving)?;
            return Err(error.into());
        }
        arriving.step = Arrive::Arrived;
        Ok(self.keep(arriving)?)
    }

    /// Undoes what the move `arriving` did to the copy parked here it was bringing back, the
    /// last first: the server's boot not starting its container, the copy put back as it was
    /// parked if it got as far as that, the move's refs removed from the container's repository,
    /// and the container stopped. Nothing when it didn't start the container.
    pub(super) fn undo_parked_arrival(&self, arriving: &Arriving) -> Result<(), Failure> {
        if arriving.step < Arrive::Container {
            return Ok(());
        }
        let name = container_named(arriving)?;
        self.set_autostart(&name, false).map_err(internal)?;
        self.boot(&name).map_err(internal)?;
        let repo = self.container_repository(self.worktree_container(&name).map_err(internal)?)?;
        if arriving.step >= Arrive::Checkout {
            put_back(&repo, arriving)?;
        }
        repo.forget_move(&arriving.coming.id.0).map_err(wire::git)?;
        self.shut_down(&name).map_err(internal)
    }

    /// Discards what changed in the copy of the worktree `worktree` of the project known by
    /// `key` parked in a container here since the work left it: the container started for it,
    /// then stopped again.
    pub(super) fn discard_in_container(
        &self,
        key: &Key,
        worktree: &WorktreeId,
    ) -> Result<(), Failure> {
        let parked = self.parked_container(key, worktree)?.ok_or_else(|| not_parked(worktree))?;
        self.boot(&parked.name).map_err(internal)?;
        let discard = (self.worktree_container(&parked.name).map_err(internal))
            .and_then(|container| self.container_repository(container))
            .map(|repo| repo.discard_parked_changes(&parked.folder, &worktree.0, &parked.branch));
        self.shut_down(&parked.name).map_err(internal)?;
        discarded(discard?, worktree)
    }

    /// Removes the copy of the worktree `worktree` of the project known by `key` parked in a
    /// container here, whatever that loses, with its container; and when `delete_branch`, the
    /// branch it was parked on where the server's repository keeps it, as itself too unless
    /// another of the server's worktrees has it, as long as it still points where the
    /// container had it. Nothing when no copy of it is parked here.
    pub(super) fn remove_parked_container(
        &self,
        key: &Key,
        worktree: &WorktreeId,
        delete_branch: bool,
    ) -> Result<(), Failure> {
        let Some(parked) = self.parked_container(key, worktree)? else {
            return Ok(());
        };
        self.remove_container(&parked.name).map_err(internal)?;
        if !delete_branch {
            return Ok(());
        }
        let Some((server, _)) = self.repositories(key).into_iter().next() else {
            return Ok(());
        };
        let (id, branch) = (&worktree.0, &parked.branch);
        let Some(tip) = server.kept_tip(id, branch).map_err(wire::git)? else {
            return Ok(());
        };
        let as_itself = !self.heads(key, worktree)?.contains(branch);
        if let Err(error) = server.delete_kept(id, branch, as_itself, &tip) {
            log::info!("{}'s branch stays: {}", parked.folder.display(), error.message);
        }
        Ok(())
    }

    /// The copy of the worktree `worktree` of the project known by `key` parked in a container
    /// on the server; none when none is.
    fn parked_container(
        &self,
        key: &Key,
        worktree: &WorktreeId,
    ) -> Result<Option<Parked>, Failure> {
        let Some(ContainerCopy { name, folder, record }) = self.container_copy(key, worktree)?
        else {
            return Ok(None);
        };
        Ok(match record.state {
            State::Parked { branch } => Some(Parked { name, folder, branch }),
            State::Current => None,
        })
    }
}

fn internal(detail: String) -> Failure {
    Failure::new(Code::Internal, detail)
}
