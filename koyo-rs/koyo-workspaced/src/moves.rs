//! A worktree's move between hosts (`docs/hosts.md` 4), as the workspace service runs it: the
//! window asks the host the worktree is current on, the source, what a move to another host of
//! the pool would do, starts it, cancels it while it waits, and hears it as it stands with the
//! project's worktrees (`Worktree::moving`). The source runs the sequence (`leave`), holding the
//! worktree's chats on its own agent host from the start, a hold that's the move's until it
//! releases it or forgets the chats, and reaching the destination's service as a client through
//! its own gateway (`reach`), and its agent host the same way to hand the chats over (`chats`);
//! the destination takes its part
//! (`arrive`), on a server in a container of its own (`arrival`), or back in the stopped
//! container its copy was parked in (`back`), and fetches the move's commits over a connection
//! the source opened (`pipe`), on a server served from the worktree's container. Each host keeps
//! a move in its store until it's settled (`settle`, `settling`).
//!
//! The same pipe brings a new worktree's base from the host it's read on to the one the worktree
//! is made on (`base`), and a project's environment saved on a server to this Mac's repository
//! (`take`); and a worktree removed here has its parked copies on the hosts its record names
//! removed too (`parked`).

mod arrive;
mod arrival;
mod back;
pub(crate) mod base;
mod chats;
mod leave;
mod parked;

pub(crate) use self::parked::parked_hosts;
pub mod pipe;
mod reach;
mod repository;
mod settle;
mod settling;
mod take;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{
    Arriving, Asked, Code, Destination, Failure, Going, Head, Key, MoveId, MoveState, Moving,
    Reason, Reception, Started, Worktree, WorktreeId,
};
use parking_lot::{Condvar, Mutex};

use self::leave::Arrival;
use self::pipe::Pipes;
use crate::cloud::worktrees::Checkout;
use crate::service::{Service, not_listed};
use crate::store::{Leave, Leaving, minted};

/// The moves under way from and to the host.
#[derive(Default)]
pub struct Moves {
    /// The new worktrees whose base another host reads, made one at a time, so that two of a
    /// project the host hasn't don't each make a repository for it.
    making: Mutex<()>,
    /// The moves from here, by the worktree that moves, as they stand: from the moment one
    /// starts until it ends, and after it couldn't be made, until it's tried again.
    leaving: Mutex<HashMap<WorktreeId, Underway>>,
    /// The moves to here as this run holds them, locked through each step a move's source
    /// asks for, so those are taken one at a time; a move's receiving runs on a thread of its
    /// own, outside it.
    arriving: Mutex<Arrivals>,
    /// Told each time a move to here is no longer being received.
    received: Condvar,
    /// The fetches of commits from other hosts waiting for the connection they go over.
    pub pipes: Pipes,
    /// Whether a thread follows the pool for the removals owed to its other hosts.
    following: Mutex<bool>,
    /// Whether a thread tells the removals owed again, each time after a while.
    retrying: Mutex<bool>,
    /// The removals owed to the pool's other hosts, told by one thread at a time.
    telling: Mutex<()>,
}

/// The moves to here being received, each with whether the last answer to its source said the
/// environment it needs was being made, and how those that ended without arriving ended, until
/// their sources settle them.
#[derive(Default)]
struct Arrivals {
    receiving: HashMap<MoveId, bool>,
    ended: HashMap<MoveId, Reception>,
}

/// A move from here as it stands.
struct Underway {
    id: MoveId,
    to: DeviceId,
    state: MoveState,
}

impl Underway {
    /// Whether the move waits or is under way: it didn't fail.
    fn going(&self) -> bool {
        !matches!(self.state, MoveState::Failed { .. })
    }
}

impl Moves {
    /// How the move of `worktree` from here stands, if there's one.
    pub fn moving(&self, worktree: &WorktreeId) -> Option<Moving> {
        (self.leaving.lock().get(worktree)).map(|underway| Moving {
            to: underway.to,
            state: underway.state.clone(),
        })
    }

    /// Whether a move of `worktree` from here is under way, waiting or not.
    fn under_way(&self, worktree: &WorktreeId) -> bool {
        self.leaving.lock().get(worktree).is_some_and(Underway::going)
    }

    /// Sets the move `id` of `worktree` to `state`, unless it's no longer the one under way;
    /// whether it is.
    fn set(&self, worktree: &WorktreeId, id: &MoveId, state: MoveState) -> bool {
        match self.leaving.lock().get_mut(worktree) {
            Some(underway) if underway.id == *id => {
                underway.state = state;
                true
            }
            _ => false,
        }
    }

    /// Ends the move `id` of `worktree`: gone when it was made, else failed for `made`'s reason.
    fn end(&self, worktree: &WorktreeId, id: &MoveId, made: Result<(), Reason>) {
        let mut leaving = self.leaving.lock();
        let Some(underway) = (leaving.get_mut(worktree)).filter(|underway| underway.id == *id)
        else {
            return;
        };
        match made {
            Ok(()) => drop(leaving.remove(worktree)),
            Err(reason) => underway.state = MoveState::Failed { reason },
        }
    }
}

/// How a move stands while its hold waits for `chats` chats at work: waiting for them, or, with
/// none, under way, as the hold is taken at once.
fn waiting(chats: usize) -> MoveState {
    match u32::try_from(chats) {
        Ok(0) => MoveState::Moving { environment: false },
        Ok(chats) => MoveState::Waiting { chats },
        Err(_) => MoveState::Waiting { chats: u32::MAX },
    }
}

/// Why a move doesn't go on: what stops it, or the request failing.
#[derive(Debug)]
pub(crate) enum Stop {
    Unmovable(Reason),
    Failure(Failure),
}

impl Stop {
    /// What stops the move: the reason, or the failure as one.
    fn reason(self) -> Reason {
        match self {
            Stop::Unmovable(reason) => reason,
            Stop::Failure(failure) => failed(failure.message),
        }
    }
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        Stop::Failure(failure)
    }
}

impl From<Reason> for Stop {
    fn from(reason: Reason) -> Self {
        Stop::Unmovable(reason)
    }
}

/// A step of a move that failed part way, for `detail`: what git, a host or the service said.
fn failed(detail: impl Into<String>) -> Reason {
    Reason::Failed {
        detail: detail.into(),
    }
}

/// A worktree of the host's, as a move from here finds it.
pub(crate) struct Found {
    pub project: PathBuf,
    /// The repository its checkout is a worktree of: the project's, or its container's own.
    pub repo: koyo_git::Repo,
    pub worktree: Worktree,
    /// What it's called, which a checkout it arrives in is named after.
    pub called: String,
}

impl Found {
    /// The branch checked out, or for a detached checkout its commit.
    fn branch(&self) -> String {
        match &self.worktree.head {
            Head::Branch(branch) => branch.clone(),
            Head::Detached(commit) => commit.chars().take(7).collect(),
        }
    }
}

impl Service {
    /// What moving the worktree `worktree` of `project` would do, asked of each other host of
    /// the pool at once: the chats it takes and the terminals it stops, read here once, and how
    /// it arrives on each host or what stops it there; or what stops it here. Nothing changes.
    pub(crate) fn ask_move(&self, project: &Path, worktree: &WorktreeId) -> Result<Asked, Failure> {
        let found = self.found(project, worktree)?;
        if self.moves.under_way(worktree) {
            return Ok(Asked::Unmovable {
                reason: Reason::Moving,
            });
        }
        let movable = match self.movable(&found) {
            Ok(movable) => movable,
            Err(Stop::Unmovable(reason)) => return Ok(Asked::Unmovable { reason }),
            Err(Stop::Failure(failure)) => return Err(failure),
        };
        let path = &found.worktree.path;
        let members = reach::pool(&self.gateway)?;
        let hosts: Vec<(DeviceId, bool)> = reach::other_hosts(&members).collect();
        let checked: Vec<(DeviceId, Result<Arrival, Stop>)> = std::thread::scope(|scope| {
            let asks: Vec<_> = (hosts.into_iter())
                .map(|(to, online)| {
                    let (found, movable, members) = (&found, &movable, &members[..]);
                    let ask = scope.spawn(move || {
                        if !online {
                            return Err(Stop::Unmovable(Reason::Offline));
                        }
                        let names = reach::names(members, to)?;
                        self.ready(found, movable, names).map(|ready| ready.arrival)
                    });
                    (to, ask)
                })
                .collect();
            (asks.into_iter())
                .map(|(to, ask)| {
                    let stopped = || Failure::new(Code::Internal, "The check of a host stopped.");
                    (to, ask.join().unwrap_or_else(|_| Err(stopped().into())))
                })
                .collect()
        });
        let first = checked
            .iter()
            .any(|(_, checked)| matches!(checked, Ok(Arrival::First)));
        let files = if first {
            let offered = koyo_git::offered_files(&self.places.of(path), path)
                .map_err(crate::wire::git)?;
            offered.into_iter().map(crate::wire::offered).collect()
        } else {
            Vec::new()
        };
        let destinations = (checked.into_iter())
            .map(|(host, checked)| Destination {
                host,
                going: match checked {
                    Ok(Arrival::First) => Going::Arrives {
                        arrival: Arriving::First {
                            files: files.clone(),
                        },
                    },
                    Ok(Arrival::Parked) => Going::Arrives {
                        arrival: Arriving::Parked,
                    },
                    Err(stop) => Going::Stopped {
                        reason: stop.reason(),
                    },
                },
            })
            .collect();
        Ok(Asked::Movable {
            chats: self.agents.chats(path)?,
            terminals: self.terminals.running_in(path)?,
            destinations,
        })
    }

    /// Starts moving the worktree `worktree` of `project` to `to`, with the ignored files
    /// `files` on a first arrival: keeps the move in the store, then, on a thread of its own,
    /// asks this host's agent host to hold the worktree's chats for it, waits until they're
    /// held, and goes on; the project's followers hear it as it stands. Refused while one is
    /// under way, and when the chats can't be reached.
    pub(crate) fn start_move(
        self: &Arc<Self>,
        project: &Path,
        worktree: &WorktreeId,
        to: DeviceId,
        files: Vec<String>,
    ) -> Result<Started, Failure> {
        let found = self.found(project, worktree)?;
        let leaving = Leaving {
            id: MoveId(minted()),
            to,
            project: project.to_owned(),
            worktree: worktree.clone(),
            folder: found.worktree.path.clone(),
            branch: found.branch(),
            moves: found.worktree.moves,
            step: Leave::Wait,
            sent: None,
        };
        let id = leaving.id.clone();
        let chats = self.agents.chats(&leaving.folder)?;
        let at_work = chats.iter().filter(|chat| chat.at_work).count();
        let hold = self.agents.hold(&leaving.folder, &id)?;
        let mut moving = self.moves.leaving.lock();
        if moving.get(worktree).is_some_and(Underway::going) {
            return Err(Failure::new(
                Code::Refused,
                format!("The worktree {worktree} is moving already."),
            ));
        }
        self.store
            .lock()
            .keep_leaving(leaving.clone())
            .map_err(|error| {
                Failure::new(Code::Internal, format!("Couldn't keep the move: {error}"))
            })?;
        let underway = Underway {
            id: id.clone(),
            to,
            state: waiting(at_work),
        };
        moving.insert(worktree.clone(), underway);
        drop(moving);
        let departure = leave::Departure::new(self, found, leaving, files);
        if let Err(error) = departure.spawn(hold) {
            self.moves.leaving.lock().remove(worktree);
            if let Err(error) = self.store.lock().settled_leaving(&id) {
                log::warn!("couldn't let go of the move {id}: {error}");
            }
            return Err(Failure::new(
                Code::Internal,
                format!("Couldn't start the move: {error}"),
            ));
        }
        self.follows.changed(project);
        Ok(Started { id })
    }

    /// Cancels the move of the worktree `worktree` of `project` while it waits, which it holds
    /// still meanwhile, so that it doesn't go on: its hold of the chats is released, which ends
    /// its wait, the store lets go of it, and only then is it no longer under way and do the
    /// project's followers hear so. Its thread, woken, has nothing left to do. Refused once it's
    /// under way, and when the hold can't be released or the store can't let go of it.
    pub(crate) fn cancel_move(&self, project: &Path, worktree: &WorktreeId) -> Result<(), Failure> {
        let mut leaving = self.moves.leaving.lock();
        let id = match leaving.get(worktree).map(|underway| (&underway.id, &underway.state)) {
            Some((id, MoveState::Waiting { .. })) => id.clone(),
            Some((_, MoveState::Moving { .. })) => {
                return Err(Failure::new(
                    Code::Refused,
                    "The move is under way, past the point it could be cancelled.",
                ));
            }
            Some((_, MoveState::Failed { .. })) | None => {
                return Err(Failure::new(
                    Code::NotFound,
                    format!("No move of the worktree {worktree} waits."),
                ));
            }
        };
        self.agents.release(&id)?;
        self.store
            .lock()
            .settled_leaving(&id)
            .map_err(|error| {
                Failure::new(Code::Internal, format!("Couldn't let go of the move: {error}"))
            })?;
        leaving.remove(worktree);
        drop(leaving);
        self.follows.changed(project);
        Ok(())
    }

    /// Refuses with [`Code::Moving`] what can't be done to the worktree `worktree` while a move
    /// of it waits or is under way, removing it: the window says why in its own words of the
    /// move as it hears it (`docs/hosts.md` 6.5).
    pub(crate) fn not_moving(&self, worktree: &WorktreeId) -> Result<(), Failure> {
        if self.moves.under_way(worktree) {
            return Err(Failure::new(
                Code::Moving,
                format!("The worktree {worktree} is moving."),
            ));
        }
        Ok(())
    }

    /// What `found` moves as, checked here: its branch, the project's key, and whether it has an
    /// environment as it stands; or what stops it here, whatever host it moves to.
    fn movable(&self, found: &Found) -> Result<Movable, Stop> {
        if found.worktree.main {
            return Err(Reason::MainCheckout.into());
        }
        let Head::Branch(branch) = &found.worktree.head else {
            return Err(Reason::Detached.into());
        };
        let path = &found.worktree.path;
        if let Some(refusal) = found.repo.refusal(path).map_err(crate::wire::git)? {
            return Err(crate::wire::reason(refusal).into());
        }
        let key = (self.store.lock().key(&found.project).cloned())
            .ok_or_else(|| not_listed(&found.project))?;
        let environment = koyo_git::environment_in(&self.places.of(path), path);
        Ok(Movable {
            branch: branch.clone(),
            key,
            environment: environment.map_err(crate::wire::git)?,
        })
    }

    /// The worktree `worktree` of `project`, current here, in a folder or in a container of its
    /// own, as it's listed now.
    fn found(&self, project: &Path, worktree: &WorktreeId) -> Result<Found, Failure> {
        let Checkout {
            repo,
            worktree,
            called,
        } = self.checkout(project, worktree)?;
        Ok(Found {
            project: project.to_owned(),
            repo,
            worktree,
            called,
        })
    }
}

/// What a worktree moves as, checked on the host it leaves.
pub(super) struct Movable {
    pub branch: String,
    /// The key of its project.
    pub key: Key,
    /// Whether it has an environment, `.koyo/koyo.yml`, as it stands: a server needs one.
    pub environment: bool,
}
