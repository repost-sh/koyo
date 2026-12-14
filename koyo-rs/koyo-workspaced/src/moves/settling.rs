//! How a move from this host ends once the destination was asked to receive it (`docs/hosts.md`
//! 4.3, H12): the destination's answer to `SettleMove` decides, asked until it answers. When it
//! has the worktree whole, the copy here is parked and its chats forgotten here (step 9), which
//! ends the move's hold of them. When not, it's undone here as it was there, where the
//! destination's agent host forgot what it took in of the chats, and the move's hold here is
//! released. A copy in a container on a server is parked in the container's own repository, and
//! the container with it, stopped (`docs/cloud.md` 3.6).
//!
//! So settling reaches each agent host from the service on its own host: the source's here, the
//! destination's in `SettleMove`. Every way a move from here ends releases its hold or forgets
//! the chats before the store lets go of the move, asked until the agent host answers, or, for a
//! cancel, refused when it doesn't: the hold is the move's, kept by the agent host through any
//! restart of either, so that no turn starts until then. A move the store kept unsettled when the
//! service started is settled the same way.

use std::sync::Arc;
use std::time::Duration;

use koyo_daemon::backoff::Backoff;
use koyo_place::Place;
use koyo_workspace_control::{MoveState, Reason, Session};

use super::reach;
use super::{Underway, failed};
use crate::record::State;
use crate::service::Service;
use crate::store::{Leave, Leaving};
use crate::wire;

/// The waits of a move between asks of a host that doesn't answer yet: a second, doubled each
/// time up to a minute.
pub(super) const ASKING: Backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(60));

impl Service {
    /// Settles each move from here the store kept unsettled, on a thread of its own: one that
    /// never reached its destination is undone here, and the destination is asked about the
    /// rest until it answers.
    pub(crate) fn settle_unsettled(self: &Arc<Self>) {
        let kept = self.store.lock().leaving().to_vec();
        for leaving in kept {
            let underway = Underway {
                id: leaving.id.clone(),
                to: leaving.to,
                state: MoveState::Moving { environment: false },
            };
            (self.moves.leaving.lock()).insert(leaving.worktree.clone(), underway);
            let service = Arc::clone(self);
            let spawned = std::thread::Builder::new()
                .name(format!("move-{}", leaving.id))
                .spawn(move || settle_kept(&service, &leaving));
            if let Err(error) = spawned {
                log::error!("couldn't start a thread to settle a move: {error}");
            }
        }
    }
}

/// Settles the move `leaving` kept unsettled when the service started.
fn settle_kept(service: &Arc<Service>, leaving: &Leaving) {
    let cut = failed("The host stopped part way, and the move was undone.");
    let made = if leaving.step < Leave::Send {
        Err(undone_here(service, leaving, cut))
    } else {
        let peer = reach::peer(&service.gateway, leaving.to, &service.release);
        settle(service, &peer, leaving, cut)
    };
    service.moves.end(&leaving.worktree, &leaving.id, made);
    service.follows.changed(&leaving.project);
}

/// Asks the destination of `leaving` to settle it, until it answers: when it has the worktree
/// whole, the copy here is parked, its chats forgotten, and the move ends made; when not, it's
/// undone here as it was there, and ends for the reason `unmade`.
pub(super) fn settle(
    service: &Service,
    peer: &Session,
    leaving: &Leaving,
    unmade: Reason,
) -> Result<(), Reason> {
    let settled = |client: koyo_workspace_control::Client| {
        client.settle_move(&leaving.id, &leaving.worktree, leaving.moves)
    };
    let whole = asked(
        || match peer.client().and_then(settled) {
            Ok(settled) => Some(settled.whole),
            Err(error) => {
                log::info!("the move {} isn't settled yet: {error}", leaving.id);
                None
            }
        },
    );
    if !whole {
        return Err(undone_here(service, leaving, unmade));
    }
    park(service, leaving).map_err(|error| {
        log::error!(
            "the move {} turned over but couldn't park: {error}",
            leaving.id
        );
        failed(error)
    })
}

/// What `ask` answers, asked again after each wait [`ASKING`] says until it answers.
pub(super) fn asked<T>(mut ask: impl FnMut() -> Option<T>) -> T {
    let mut backoff = ASKING;
    loop {
        if let Some(answer) = ask() {
            return answer;
        }
        let _ = crossbeam_channel::after(backoff.next_wait()).recv();
    }
}

/// Parks the copy `leaving` left, in its container's own repository for a copy in a container,
/// which is parked around it (`cloud::worktrees::park`), then settles the move.
fn park(service: &Service, leaving: &Leaving) -> Result<(), String> {
    let parked = || park_copy(service, leaving);
    match service.places.of(&leaving.folder) {
        Place::Here => parked()?,
        Place::Container(container) => {
            let worktree = (leaving.project.as_path(), &leaving.worktree);
            service.park_container(worktree, container.name(), parked)?;
        }
    }
    (service.store.lock().settled_leaving(&leaving.id)).map_err(|error| error.to_string())
}

/// Parks the copy `leaving` left: its snapshot kept under the copy's refs in the repository it's
/// a worktree of, its record parked, the move's refs removed, and its chats forgotten.
fn park_copy(service: &Service, leaving: &Leaving) -> Result<(), String> {
    let sent = leaving.sent.as_ref().ok_or("The move kept no snapshot.")?;
    let copy = &leaving.worktree.0;
    let repo = (service.checkout_repository(&leaving.project, &leaving.folder))
        .map_err(|failure| failure.message)?;
    (repo.park(copy, &wire::snapshot(sent))).map_err(|error| error.message)?;
    let place = service.places.of(&leaving.folder);
    let git_dir = koyo_git::git_dir(&place, &leaving.folder).map_err(|error| error.message)?;
    let parked = State::Parked {
        branch: leaving.branch.clone(),
    };
    (service.records.update(&place, &git_dir, |record| record.state = parked))
        .map_err(|error| error.to_string())?;
    (repo.forget_move(&leaving.id.0)).map_err(|error| error.message)?;
    forget_chats(service, leaving);
    Ok(())
}

/// Forgets the chats of the move `leaving` here, which the destination has whole, which ends
/// the move's hold of them: asked until the agent host answers.
fn forget_chats(service: &Service, leaving: &Leaving) {
    asked(|| {
        (service.agents.forget(&leaving.folder))
            .inspect_err(|failure| log::info!("{}", failure.message))
            .ok()
    });
}

/// Undoes what the move `leaving` did here and lets go of it ([`let_go`]), which ends for the
/// reason `unmade`.
pub(super) fn undone_here(service: &Service, leaving: &Leaving, unmade: Reason) -> Reason {
    let_go(service, leaving);
    unmade
}

/// Lets go of the move `leaving` here: its snapshot forgotten in the repository its checkout is
/// a worktree of, its hold of the worktree's chats released, asked until the agent host answers,
/// and the store's record of it with them.
fn let_go(service: &Service, leaving: &Leaving) {
    let forgotten = (service.checkout_repository(&leaving.project, &leaving.folder))
        .and_then(|repo| repo.forget_move(&leaving.id.0).map_err(wire::git));
    if let Err(failure) = forgotten {
        log::warn!("couldn't forget the move {}: {}", leaving.id, failure.message);
    }
    asked(|| {
        (service.agents.release(&leaving.id))
            .inspect_err(|failure| log::info!("{}", failure.message))
            .ok()
    });
    if let Err(error) = service.store.lock().settled_leaving(&leaving.id) {
        log::warn!("couldn't let go of the move {}: {error}", leaving.id);
    }
}
