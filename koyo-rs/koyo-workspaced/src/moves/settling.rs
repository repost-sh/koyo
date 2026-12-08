//! How a move from this host ends once the destination was asked to receive it (`docs/hosts.md`
//! 4.3, H12): the destination's answer to `moves.settle` decides, asked until it answers. When it
//! has the worktree whole, the copy here is parked and its chats forgotten here (step 9), which
//! ends the move's hold of them. When not, it's undone here as it was there, where the
//! destination's agent host forgot what it took in of the chats, and the move's hold here is
//! released.
//!
//! So settling reaches each agent host from the service on its own host: the source's here, the
//! destination's in `moves.settle`. Every way a move from here ends releases its hold or forgets
//! the chats, asked until the agent host answers, before the store lets go of the move: the hold
//! is the move's, kept by the agent host through any restart of either, so that no turn starts
//! until then. A move the store kept unsettled when the service started is settled the same way.

use std::sync::Arc;
use std::time::Duration;

use koyo_git::Repo;
use koyo_workspace_control::{Client, MoveState, Unmovable};

use super::{Underway, reach, words};
use crate::record::{self, State};
use crate::service::Service;
use crate::store::{Leave, Leaving};
use crate::wire;

/// The longest a move waits before asking again how it stands.
const ASK_AT_MOST: Duration = Duration::from_secs(60);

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
                state: MoveState::Moving,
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
    let cut = words::stopped(
        &leaving.branch,
        "The host stopped part way, and the move was undone.",
    );
    let made = if leaving.step < Leave::Send {
        Err(undone_here(service, leaving, cut))
    } else {
        let client = reach::client(&service.gateway, leaving.to, &service.release);
        settle(service, &client, leaving, cut)
    };
    service.moves.end(&leaving.worktree, &leaving.id, made);
    service.follows.changed(&leaving.project);
}

/// Asks the destination of `leaving` to settle it, until it answers: when it has the worktree
/// whole, the copy here is parked, its chats forgotten, and the move ends made; when not, it's
/// undone here as it was there, and ends as `failed` says.
pub(super) fn settle(
    service: &Service,
    client: &Client,
    leaving: &Leaving,
    failed: Unmovable,
) -> Result<(), Unmovable> {
    let whole = asked(
        || match client.settle_move(&leaving.id, &leaving.worktree, leaving.moves) {
            Ok(settled) => Some(settled.whole),
            Err(error) => {
                log::info!("the move {} isn't settled yet: {error}", leaving.id);
                None
            }
        },
    );
    if !whole {
        return Err(undone_here(service, leaving, failed));
    }
    park(service, leaving).map_err(|error| {
        log::error!(
            "the move {} turned over but couldn't park: {error}",
            leaving.id
        );
        words::stopped(&leaving.branch, &error)
    })
}

/// What `ask` answers, asked again, each time after waiting twice as long as the time before
/// up to [`ASK_AT_MOST`], until it answers.
pub(super) fn asked<T>(mut ask: impl FnMut() -> Option<T>) -> T {
    let mut wait = Duration::from_secs(1);
    loop {
        if let Some(answer) = ask() {
            return answer;
        }
        let _ = crossbeam_channel::after(wait).recv();
        wait = (wait * 2).min(ASK_AT_MOST);
    }
}

/// Parks the copy `leaving` left: its snapshot kept under the copy's refs, its record parked,
/// the move's refs removed, its chats forgotten and the move settled.
fn park(service: &Service, leaving: &Leaving) -> Result<(), String> {
    let sent = leaving.sent.as_ref().ok_or("The move kept no snapshot.")?;
    let copy = &leaving.worktree.0;
    let repo = Repo::open(&leaving.project).map_err(|error| error.message)?;
    repo.unpark(copy).map_err(|error| error.message)?;
    (repo.park(copy, &wire::snapshot(sent))).map_err(|error| error.message)?;
    let git_dir = koyo_git::git_dir(&leaving.folder).map_err(|error| error.message)?;
    let parked = State::Parked {
        branch: leaving.branch.clone(),
    };
    record::update(&git_dir, |record| record.state = parked).map_err(|error| error.to_string())?;
    (repo.forget_move(&leaving.id.0)).map_err(|error| error.message)?;
    forget_chats(service, leaving);
    (service.store.lock().settled_leaving(&leaving.id)).map_err(|error| error.to_string())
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

/// Undoes what the move `leaving` did here and lets go of it ([`let_go`]), which ends as
/// `failed` says.
pub(super) fn undone_here(service: &Service, leaving: &Leaving, failed: Unmovable) -> Unmovable {
    let_go(service, leaving);
    failed
}

/// Lets go of the move `leaving` here: its snapshot forgotten, its hold of the worktree's chats
/// released, asked until the agent host answers, and the store's record of it with them.
pub(super) fn let_go(service: &Service, leaving: &Leaving) {
    let forgotten = Repo::open(&leaving.project).and_then(|repo| repo.forget_move(&leaving.id.0));
    if let Err(error) = forgotten {
        log::warn!("couldn't forget the move {}: {}", leaving.id, error.message);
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
