//! The end of a move to this host, as the destination takes it: turned over (`docs/hosts.md` 4.3,
//! step 9), the worktree recorded current here with one move more, then settled when the source
//! asks. A move is whole here when the worktree's copy here has made more moves than the move
//! started with: it turned over here, whether it's current here still or moved on since. A
//! whole move has its refs removed; one that isn't has what it did here undone: the chats this
//! host's agent host took in for its checkout forgotten, the checkout it made removed or the
//! parked copy it brought forward put back, and a repository made for it removed when nothing
//! else arrived in it. Discard Its Changes (4.6) is here too: it puts a
//! parked copy back to what left it, so a move back to it can be tried again.
//!
//! On a server, the worktree turns over in the container it arrived in, which the server's boot
//! then starts and a keeper keeps running (`docs/cloud.md` 3.6); a whole move's refs go from the
//! container's repository too, and an undone one's container goes, with the move's own
//! repository (`arrival`), or, back to a copy parked here, is parked again (`back`); and a copy
//! parked here has its changes discarded in its container.

use std::sync::Arc;

use koyo_git::{Arrival, MoveError, Repo};
use koyo_workspace_control::{Code, Failure, Key, MoveId, Settled, WorktreeId};

use super::arrive::{Copy, copy_in};
use crate::cloud::worktrees::in_containers;
use crate::record::{Record, State};
use crate::service::{Service, stored};
use crate::store::{Arrive, Arriving, Landing};
use crate::wire;

impl Service {
    /// Records the worktree of the move `id`, which arrived here, current here with one move
    /// more, its container, on a server, started by the server's boot first and kept running
    /// after; the project's followers then list it.
    pub(crate) fn turn_over(self: &Arc<Self>, id: &MoveId) -> Result<(), Failure> {
        let _one = self.moves.arriving.lock();
        let arriving = self.kept_arriving(id).ok_or_else(|| no_move(id))?;
        if arriving.step != Arrive::Arrived {
            return Err(Failure::new(
                Code::Refused,
                format!("The move {id} hasn't arrived here."),
            ));
        }
        if in_containers() {
            self.autostart_arrived(&arriving)?;
        }
        let record = Record {
            id: arriving.coming.worktree.clone(),
            state: State::Current,
            moves: arriving.coming.moves + 1,
            parked: arriving.coming.parked.clone(),
        };
        let place = self.places.of(&arriving.folder);
        let git_dir = koyo_git::git_dir(&place, &arriving.folder).map_err(wire::git)?;
        (self.records.bring(&place, &git_dir, &record))
            .map_err(|error| crate::service::unkept(&arriving.folder, &error))?;
        if in_containers() {
            self.keep_arrived(&arriving)?;
        }
        self.follows.changed(&arriving.project);
        Ok(())
    }

    /// Ends the move `id` of `worktree`, which had made `moves` moves before it: whole when the
    /// worktree's copy here has made more since, its refs then removed; else what it did here
    /// undone. A move this host let go of already is whole as its copy here says. Refused while
    /// it's being received.
    pub(crate) fn settle_move(
        &self,
        id: &MoveId,
        worktree: &WorktreeId,
        moves: u32,
    ) -> Result<Settled, Failure> {
        let mut arrivals = self.moves.arriving.lock();
        if arrivals.receiving.contains_key(id) {
            return Err(Failure::new(
                Code::Refused,
                format!("The move {id} is still arriving here."),
            ));
        }
        arrivals.ended.remove(id);
        let Some(arriving) = self.kept_arriving(id) else {
            return Ok(Settled {
                whole: self.moved_here(worktree, moves)?,
            });
        };
        let place = self.places.of(&arriving.folder);
        let whole = (koyo_git::git_dir(&place, &arriving.folder).ok())
            .map(|git_dir| self.records.existing(&place, &git_dir))
            .transpose()
            .map_err(|error| crate::service::unkept(&arriving.folder, &error))?
            .flatten()
            .is_some_and(|record| record.id == arriving.coming.worktree && record.moves > moves);
        if whole {
            self.open(&arriving.project)?.forget_move(&id.0).map_err(wire::git)?;
            let checkout = self.checkout_repository(&arriving.project, &arriving.folder)?;
            if in_containers() {
                checkout.forget_move(&id.0).map_err(wire::git)?;
            }
            if matches!(arriving.landing, Landing::Parked { .. }) {
                checkout.unpark(&arriving.coming.worktree.0).map_err(wire::git)?;
            }
        } else {
            self.undo_arriving(&arriving)?;
        }
        (self.store.lock().settled_arriving(id)).map_err(|error| stored(&error))?;
        Ok(Settled { whole })
    }

    /// Discards what changed in the copy of the worktree `worktree` of the project known by
    /// `key` parked here since the work left it, on a server in its container (`back`).
    pub(crate) fn discard_parked_changes(
        &self,
        key: &Key,
        worktree: &WorktreeId,
    ) -> Result<(), Failure> {
        let _one = self.moves.arriving.lock();
        if self.unsettled_here(worktree) {
            return Err(not_parked(worktree));
        }
        if in_containers() {
            return self.discard_in_container(key, worktree);
        }
        let Some(Copy {
            repo,
            folder,
            record:
                Record {
                    state: State::Parked { branch },
                    ..
                },
            ..
        }) = copy_in(self, &self.repositories(key), worktree)?
        else {
            return Err(not_parked(worktree));
        };
        discarded(repo.discard_parked_changes(&folder, &worktree.0, &branch), worktree)
    }

    /// Undoes what the move `arriving` did here, each step it reached the last first: the
    /// chats taken in for its checkout forgotten, which only an arrived move has; the checkout
    /// it made removed and its branch put back, or the parked copy it brought forward put back,
    /// or on a server what it did in a container (`arrival`); its refs removed; and a repository
    /// made for it removed when nothing else arrived in it.
    pub(super) fn undo_arriving(&self, arriving: &Arriving) -> Result<(), Failure> {
        if arriving.step == Arrive::Arrived {
            self.agents.forget(&arriving.folder)?;
        }
        let repo = self.open(&arriving.project).ok();
        if in_containers() {
            self.undo_in_container(arriving)?;
        } else if let Some(repo) = &repo
            && arriving.step >= Arrive::Checkout
        {
            put_back(repo, arriving)?;
        }
        if let Some(repo) = &repo {
            repo.forget_move(&arriving.coming.id.0).map_err(wire::git)?;
        }
        if arriving.made {
            self.unmake_repository(&arriving.project, Some(&arriving.coming.id))?;
        }
        Ok(())
    }

    /// The move `id` to here the store keeps, if it does.
    pub(super) fn kept_arriving(&self, id: &MoveId) -> Option<Arriving> {
        (self.store.lock().arriving().iter())
            .find(|arriving| arriving.coming.id == *id)
            .cloned()
    }

    /// Whether a copy here of `worktree`, on a server its container, has made more than `moves`
    /// moves.
    fn moved_here(&self, worktree: &WorktreeId, moves: u32) -> Result<bool, Failure> {
        if in_containers() {
            let record = self.container_record(worktree)?;
            return Ok(record.is_some_and(|record| record.moves > moves));
        }
        let projects: Vec<_> = (self.store.lock().projects())
            .map(|(path, _)| path.to_owned())
            .collect();
        for project in projects {
            let Ok(listed) = self.open_listing(&project) else {
                continue;
            };
            let copy = copy_in(self, &[listed], worktree)?;
            if copy.is_some_and(|copy| copy.record.moves > moves) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Takes back what the move `arriving` did to its checkout, a worktree of `repo`, however far it
/// got: the checkout it made removed, or the parked copy it brought forward put back to what it
/// was parked with; and the branch it arrived on where it was.
pub(super) fn put_back(repo: &Repo, arriving: &Arriving) -> Result<(), Failure> {
    let arrival = Arrival {
        path: arriving.folder.clone(),
        branch: arriving.coming.branch.clone(),
        tip: arriving.coming.sent.tip.clone(),
        branch_was: arriving.was.clone(),
    };
    match &arriving.landing {
        Landing::First => repo.undo_arrival(&arrival).map_err(wire::git),
        Landing::Parked { parked_on } => {
            let copy = &arriving.coming.worktree.0;
            let put = repo.put_back(&arriving.folder, copy, parked_on, &arrival);
            put.map_err(|error| match error {
                MoveError::Refused(_) => Failure::new(
                    Code::Internal,
                    format!("{} isn't parked here.", arriving.folder.display()),
                ),
                MoveError::Failed(error) => wire::git(error),
            })
        }
    }
}

/// Why what's asked of a copy of the worktree `worktree` parked here can't be done: none is.
pub(super) fn not_parked(worktree: &WorktreeId) -> Failure {
    Failure::new(
        Code::NotFound,
        format!("No copy of the worktree {worktree} is parked here."),
    )
}

/// How discarding the changes of the parked copy of the worktree `worktree` went, as git said in
/// `discarded`.
pub(super) fn discarded(
    discarded: Result<(), MoveError>,
    worktree: &WorktreeId,
) -> Result<(), Failure> {
    match discarded {
        Ok(()) => Ok(()),
        Err(MoveError::Refused(_)) => Err(not_parked(worktree)),
        Err(MoveError::Failed(error)) => Err(wire::git(error)),
    }
}

fn no_move(id: &MoveId) -> Failure {
    Failure::new(Code::NotFound, format!("No move {id} arrives here."))
}
