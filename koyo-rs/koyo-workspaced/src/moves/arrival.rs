//! A move to a server (`docs/cloud.md` 3.6, `docs/hosts.md` 4.3): the worktree arrives in a
//! container of its own, as a new worktree's container is made (`crate::cloud::worktrees`). The
//! server takes it once Cloud is ready there, when the work has an environment, and when no other
//! of its worktrees, current, parked, being made or arriving, has the branch; the container is
//! named after the checkout's folder at the source, under the lock makings are named under. Its
//! steps, each kept before it's taken:
//!
//! - Send (5): the move's commits fetched from its source into the server's repository of the
//!   project; when ignored files come along, into a repository of the move's own beside it first,
//!   from which the server's takes the rest, so no other container can read them (E2).
//! - The environment of the work's `.koyo/`, committed or not, found or made; the source is told
//!   as its making begins, from the moment it's found missing, and as it ends, and says so on the
//!   worktree's row while the chats stay held.
//! - The container copied from it, the server's boot not starting it until the move turns over,
//!   `install` due at its keeper's first start, then started.
//! - Arrive (6): the move taken into the container's own repository from the server's, shared
//!   into it, and the checkout made there, recorded parked until the move turns over.
//! - Files (7): the ignored files written into it, never over a file there, and the move's own
//!   repository removed; Koyo's files in its home, and git's identity, the source's.
//!
//! Turned over (9), the server's boot starts the container, and a keeper keeps it running, whose
//! first start runs `install`. Settled whole, the move's refs go from the container's repository
//! too; undone, the container goes, and the move's own repository. A worktree whose copy is
//! parked here in a stopped container comes back to it instead (`back`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_git::{Kept, Repo};
use koyo_place::Container;
use koyo_workspace_control::{
    Code, Coming, Failure, Key, Readiness, Reason, Reception, WorktreeId,
};

use super::arrive::{Halt, Place};
use crate::cloud::worktrees::{Copied, own_repository, remove_own, setup};
use crate::record::{Record, State};
use crate::service::{Service, unkept};
use crate::store::{Arrive, Arriving, Landing};
use crate::wire;

impl Service {
    /// Where a move of the worktree `worktree` of the project known by `key`, on `branch`, with
    /// an `environment` or not, would land on this server: refused unless Cloud is ready here,
    /// when the work has no environment, and when another of the server's worktrees has the
    /// branch; else in the copy of it parked here (`back`), or for the first time, in the
    /// server's repository of the project if it has one.
    pub(super) fn place_in_container(
        &self,
        key: &Key,
        worktree: &WorktreeId,
        branch: &str,
        environment: bool,
    ) -> Result<Place, Failure> {
        let readiness = self.cloud().readiness;
        if readiness != Readiness::Ready {
            return Ok(Place::Refused(Reason::NotReady { readiness }));
        }
        if !environment {
            return Ok(Place::Refused(Reason::NoEnvironment));
        }
        if self.heads(key, worktree)?.iter().any(|head| head == branch) {
            return Ok(Place::Refused(Reason::BranchOpen));
        }
        if let Some(parked) = self.parked_place(key, worktree)? {
            return Ok(parked);
        }
        let repo = self.repositories(key).into_iter().next().map(|(repo, _)| repo);
        Ok(Place::First { repo })
    }

    /// Where the checkout of a worktree called `called` arriving in the repository at `project`,
    /// known by `key`, goes on this server: in a container of its own, named after what it's
    /// called as no other container, making or move arriving here is.
    pub(super) fn container_folder(
        &self,
        project: &Path,
        key: &Key,
        called: &str,
    ) -> Result<PathBuf, Failure> {
        let name = self.container_name(project, key, &koyo_worktree_names::slugify(called))?;
        Ok(Path::new(&self.cloud.layout.work).join(name))
    }

    /// Steps 5 to 7 of the move `arriving` into a container, with its environment and its
    /// container between the first two, each kept before it's taken, as the module says; or, back
    /// to a copy parked here, as `back` says.
    pub(super) fn arrive_in_container(&self, arriving: &mut Arriving) -> Result<(), Halt> {
        if let Landing::Parked { parked_on } = arriving.landing.clone() {
            return self.arrive_parked(arriving, &parked_on);
        }
        let coming = arriving.coming.clone();
        let (id, name) = (&coming.id.0, container_named(arriving)?);
        let server = Repo::open(&koyo_git::Place::Here, &arriving.project)?;
        let own = own_repository(self.store.lock().dir(), &coming.worktree);
        self.fetch_moved(&server, &own, &coming)?;
        arriving.step = Arrive::Environment;
        self.keep_told(arriving)?;
        let repository = arriving.project.clone();
        let (project, work) = ((repository.as_path(), &coming.key), &coming.sent.work);
        let mut missing = || {
            arriving.step = Arrive::Snapshot;
            if let Err(failure) = self.keep_told(arriving) {
                let why = failure.message;
                log::error!("couldn't keep the move {id} making its environment: {why}");
            }
        };
        let environment =
            self.ensure_environment(&server, project, Kept::Move(id), work, &mut missing);
        let environment = environment.map_err(|failed| halted(failed.detail()))?;
        arriving.environment = Some(environment.clone());
        arriving.step = Arrive::Container;
        self.keep_told(arriving)?;
        self.copy_container(&Copied {
            name: &name,
            called: &coming.called,
            environment: &environment,
            project: &arriving.project,
            key: &coming.key,
            worktree: &coming.worktree,
            autostart: false,
            install: true,
        })
        .map_err(halted)?;
        self.boot(&name).map_err(halted)?;
        arriving.step = Arrive::Checkout;
        self.keep(arriving)?;
        let container = self.worktree_container(&name).map_err(halted)?;
        let repository = self.cloud.layout.repository();
        let place = koyo_git::Place::Container(container.clone());
        let repo = Repo::open(&place, Path::new(&repository))?;
        repo.take_move(&arriving.project, id)?;
        repo.arrive(&wire::snapshot(&coming.sent), &coming.branch, &arriving.folder)?;
        self.record_arrived(&coming, &arriving.folder)?;
        arriving.step = Arrive::Files;
        self.keep(arriving)?;
        self.write_arrived(&container, &own, &coming, &arriving.folder)?;
        arriving.step = Arrive::Arrived;
        Ok(self.keep(arriving)?)
    }

    /// Records the copy at `folder` the move `coming` made here, parked on its branch until the
    /// move turns over, so no client lists it meanwhile: `folder` the one this host chose for
    /// it, whose place is where the record is kept, never a path read back from where the copy
    /// is, which in a container its own code may say.
    pub(super) fn record_arrived(&self, coming: &Coming, folder: &Path) -> Result<(), Halt> {
        let record = Record {
            id: coming.worktree.clone(),
            state: State::Parked {
                branch: coming.branch.clone(),
            },
            moves: coming.moves,
            parked: coming.parked.clone(),
        };
        let place = self.places.of(folder);
        let git_dir = koyo_git::git_dir(&place, folder)?;
        (self.records.bring(&place, &git_dir, &record)).map_err(|error| unkept(folder, &error))?;
        Ok(())
    }

    /// Step 5 on a server: the commits of the move `coming` fetched into the server's repository
    /// `server`; when ignored files come along, into the repository of the move's own at `own`,
    /// beside it, first, from which the server's takes all of it but those.
    fn fetch_moved(&self, server: &Repo, own: &Path, coming: &Coming) -> Result<(), Halt> {
        if !coming.carried {
            return Ok(self.fetch(server, coming)?);
        }
        let private = server.init_beside(own)?;
        self.fetch(&private, coming)?;
        Ok(server.take_move(private.path(), &coming.id.0)?)
    }

    /// Step 7 in `container`: the ignored files that came along with the move `coming`, read out
    /// of its own repository at `own`, written into the checkout at `folder`, never over a file
    /// there, then that repository removed; Koyo's files in its home, and git's identity.
    fn write_arrived(
        &self,
        container: &Container,
        own: &Path,
        coming: &Coming,
        folder: &Path,
    ) -> Result<(), Halt> {
        if coming.carried {
            let carried = Repo::open(&koyo_git::Place::Here, own)?.moved_files(&coming.id.0)?;
            let place = koyo_git::Place::Container(container.clone());
            koyo_git::write_files(&place, folder, &carried)?;
            (remove_own(own))
                .map_err(|error| halted(format!("Couldn't remove {}: {error}", own.display())))?;
        }
        self.home_files(container).map_err(halted)?;
        match &coming.identity {
            Some(identity) => {
                let repository = self.cloud.layout.repository();
                setup::identity(container, &repository, identity).map_err(halted)
            }
            None => Ok(()),
        }
    }

    /// Keeps `arriving`, and tells its followers when the environment it needs began or ended
    /// being made with this step: made while it's found missing.
    fn keep_told(&self, arriving: &Arriving) -> Result<(), Failure> {
        self.keep(arriving)?;
        let (id, environment) = (&arriving.coming.id, arriving.step == Arrive::Snapshot);
        let mut arrivals = self.moves.arriving.lock();
        if let Some(said) = arrivals.receiving.get_mut(id).filter(|said| **said != environment) {
            *said = environment;
            self.follows.tell_reception(id, &Reception::Receiving { environment });
        }
        Ok(())
    }

    /// Has the server's boot start the container the move `arriving` arrived in, about to turn
    /// over.
    pub(super) fn autostart_arrived(&self, arriving: &Arriving) -> Result<(), Failure> {
        let name = container_named(arriving)?;
        (self.set_autostart(&name, true)).map_err(|detail| Failure::new(Code::Internal, detail))
    }

    /// Keeps the container the move `arriving` turned over in running, its keeper's first start
    /// running `install`.
    pub(super) fn keep_arrived(self: &Arc<Self>, arriving: &Arriving) -> Result<(), Failure> {
        let name = container_named(arriving)?;
        self.keep_container(&name, &arriving.project, &arriving.coming.worktree);
        Ok(())
    }

    /// Undoes what the move `arriving` did in a container here: removes what it made for itself
    /// alone, the container it arrives in, if it was copied, and the repository of the move's own,
    /// if it was made; or, back to a copy parked here, puts that back (`back`).
    pub(super) fn undo_in_container(&self, arriving: &Arriving) -> Result<(), Failure> {
        if let Landing::Parked { .. } = arriving.landing {
            return self.undo_parked_arrival(arriving);
        }
        let name = container_named(arriving)?;
        (self.remove_container(&name)).map_err(|detail| Failure::new(Code::Internal, detail))?;
        let own = own_repository(self.store.lock().dir(), &arriving.coming.worktree);
        remove_own(&own).map_err(|error| {
            Failure::new(Code::Internal, format!("Couldn't remove {}: {error}", own.display()))
        })
    }
}

/// The container the move `arriving` arrives in, named as its checkout's folder.
pub(super) fn container_named(arriving: &Arriving) -> Result<String, Failure> {
    (arriving.folder.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| {
            let folder = arriving.folder.display();
            Failure::new(Code::Internal, format!("{folder} names no container."))
        })
}

/// A step of a move into a container that failed, as `detail` says.
pub(super) fn halted(detail: String) -> Halt {
    Halt::Failed(Failure::new(Code::Internal, detail))
}
