//! A move from this host (`docs/hosts.md` 4.3), as its source runs it on a thread of its own: it
//! waits until none of the worktree's chats is at work and holds them (steps 1 and 2), checks
//! what stops it on both hosts, stops the worktree's terminals (3), snapshots its work (4), has
//! the destination receive it (5-7), asking how that stands until it's received or isn't, hands
//! the chats over (8, `chats`), and turns it over (9).
//!
//! The store keeps the move from before it waits for the chats until the destination has
//! answered, each step written before it's taken. A move cancelled while it waits is let go of
//! by the cancel, and one that fails before the destination was asked to receive it is undone
//! here alone: its snapshot forgotten, the terminals it stopped left stopped, its hold of the
//! chats released. From there on the destination's answer to `moves.settle` decides
//! (`settling`).

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use koyo_gateway_control::{DeviceId, System};
use koyo_git::{MoveError, Ref, Repo};
use koyo_workspace_control::{
    Checked, Client, ClientError, Coming, Identity, MoveId, MoveState, Reason, Reception, Sent,
};

use super::parked::parked_hosts;
use super::reach::{self, Names};
use super::settling::{ASKING, settle, undone_here};
use super::{Found, Movable, Stop, chats, failed, pipe};
use crate::agents::Hold;
use crate::service::{Service, not_listed};
use crate::store::{Leave, Leaving};
use crate::wire;

/// How a worktree arrives on the destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arrival {
    First,
    Parked,
}

/// A move both hosts say can be made: the hosts it's between, the destination's service, and
/// how the worktree arrives there.
pub(super) struct Ready {
    pub names: Names,
    pub client: Client,
    pub arrival: Arrival,
}

impl Service {
    /// What a move of `found`, `movable` here, to the host `names` names would do, asked of that
    /// host, or what stops it there. Nothing changes.
    pub(super) fn ready(
        &self,
        found: &Found,
        movable: &Movable,
        names: Names,
    ) -> Result<Ready, Stop> {
        let Movable {
            branch,
            key,
            environment,
        } = movable;
        let client = reach::reach(&self.gateway, &self.release, &names)?;
        let checked = client.check_move(key, &found.worktree.id, branch, *environment);
        let (arrival, there) = match checked.map_err(unanswered)? {
            Checked::Refused { reason } => return Err(reason.into()),
            Checked::Parked { tip } => (Arrival::Parked, tip),
            Checked::First { tip } => (Arrival::First, tip),
        };
        if let Some(there) = there {
            let here = (found.repo.tip(&Ref::Local(branch.clone()))).map_err(wire::git)?;
            let here = here.ok_or_else(|| failed(format!("{branch} has no commits yet.")))?;
            if !found.repo.contains(&here, &there).map_err(wire::git)? {
                return Err(Reason::BranchAhead.into());
            }
        }
        Ok(Ready {
            names,
            client,
            arrival,
        })
    }

    /// What a move of `found` to `to` would do, checked here and asked of `to`, or what stops
    /// it: offline when the pool can't be read. Nothing changes.
    fn ready_to(&self, found: &Found, to: DeviceId) -> Result<Ready, Stop> {
        let members = reach::pool(&self.gateway).map_err(|failure| {
            log::info!("{}", failure.message);
            Reason::Offline
        })?;
        let names = reach::names(&members, to)?;
        let movable = self.movable(found)?;
        self.ready(found, &movable, names)
    }
}

/// A move from here as its thread runs it.
pub(super) struct Departure {
    service: Arc<Service>,
    found: Found,
    /// The move as the store keeps it, from its wait on.
    leaving: Leaving,
    /// The ignored files the person kept ticked, for a first arrival.
    files: Vec<String>,
}

impl Departure {
    pub fn new(
        service: &Arc<Service>,
        found: Found,
        leaving: Leaving,
        files: Vec<String>,
    ) -> Departure {
        Departure {
            service: Arc::clone(service),
            found,
            leaving,
            files,
        }
    }

    /// Runs the move on a thread of its own, waiting with `hold` for the move's hold of the
    /// worktree's chats.
    pub fn spawn(self, hold: Hold) -> io::Result<()> {
        std::thread::Builder::new()
            .name(format!("move-{}", self.leaving.id))
            .spawn(move || self.run(&hold))
            .map(drop)
    }

    fn run(self, hold: &Hold) {
        let made = match self.wait(hold) {
            Ok(true) => self.go(hold),
            Ok(false) => return,
            Err(reason) => Err(undone_here(&self.service, &self.leaving, reason)),
        };
        let id = &self.leaving.id;
        if let Err(reason) = &made {
            log::info!("the move {id} wasn't made: {reason:?}");
        }
        self.service.moves.end(&self.leaving.worktree, id, made);
        self.service.follows.changed(&self.found.project);
    }

    /// Steps 1 and 2: waits until none of the worktree's chats is at work, the project's
    /// followers told how many are as they finish, and holds them so no turn starts until the
    /// move ends, at once when none is; then goes on unless the move was cancelled meanwhile,
    /// which let go of it. Whether it goes on.
    fn wait(&self, hold: &Hold) -> Result<bool, Reason> {
        let (worktree, id) = (&self.leaving.worktree, &self.leaving.id);
        let waits = |chats| {
            if (self.service.moves).set(worktree, id, super::waiting(chats)) {
                self.service.follows.changed(&self.found.project);
            }
        };
        let taken = hold.take(waits).map_err(|failure| failed(failure.message))?;
        let moving = MoveState::Moving { environment: false };
        let going = taken && (self.service.moves).set(worktree, id, moving);
        if going {
            self.service.follows.changed(&self.found.project);
        }
        Ok(going)
    }

    /// Steps 3 and 4, from the checks on, each kept in the store before it's taken, then the
    /// rest.
    fn go(&self, hold: &Hold) -> Result<(), Reason> {
        let found = &self.found;
        let to = self.leaving.to;
        let ready = (self.service.ready_to(found, to))
            .map_err(|stop| undone_here(&self.service, &self.leaving, stop.reason()))?;
        let mut leaving = self.leaving.clone();
        leaving.step = Leave::Stop;
        self.keep(&leaving)?;
        if let Err(failure) = self.service.terminals.stop_in(&leaving.folder) {
            return Err(undone_here(&self.service, &leaving, failed(failure.message)));
        }
        leaving.step = Leave::Snapshot;
        self.keep(&leaving)?;
        let files = match ready.arrival {
            Arrival::First => &self.files[..],
            Arrival::Parked => &[],
        };
        let sent = match snapshot(&found.repo, &leaving, files) {
            Ok(sent) => sent,
            Err(error) => return Err(undone_here(&self.service, &leaving, wire::stopped(error))),
        };
        let coming = self.coming(&leaving, &ready.names, sent.clone(), !files.is_empty())?;
        let fetch = leaving.id.fetch();
        let pack = pipe::serve_pack(&self.service, to, found.repo.clone(), &fetch, |_| {});
        if let Err(error) = pack {
            let reason = failed(format!("Couldn't reach {}: {error}", ready.names.there));
            return Err(undone_here(&self.service, &leaving, reason));
        }
        leaving.step = Leave::Send;
        leaving.sent = Some(sent);
        self.keep(&leaving)?;
        self.deliver(&ready, leaving, (coming, files), hold)
    }

    /// Steps 5 to 9, from the destination's receiving of `coming`, with the ignored files
    /// `files`, on: the chats `hold` holds handed over once it's there, then turned over and
    /// settled.
    fn deliver(
        &self,
        ready: &Ready,
        mut leaving: Leaving,
        (coming, files): (Coming, &[String]),
        hold: &Hold,
    ) -> Result<(), Reason> {
        let (names, id, to) = (&ready.names, leaving.id.clone(), leaving.to);
        let receiving = ready.client.receive_move(coming);
        let making = |environment| self.making_environment(environment);
        let (folder, system) = match received(&ready.client, &id, receiving, &making) {
            Ok(there) => there,
            Err(reason) => return settle(&self.service, &ready.client, &leaving, reason),
        };
        log::info!("the move {id} arrived in {}", folder.display());
        leaving.step = Leave::HandOver;
        self.keep(&leaving)?;
        let arrival = chats::arrival(names, &leaving.folder, (&folder, system), files);
        if let Err(failure) = chats::hand_over(&self.service, hold, to, &arrival) {
            let reason = failed(failure.message);
            return settle(&self.service, &ready.client, &leaving, reason);
        }
        leaving.step = Leave::TurnOver;
        self.keep(&leaving)?;
        if let Err(error) = ready.client.turn_over(&id) {
            let reason = unanswered(error).reason();
            return settle(&self.service, &ready.client, &leaving, reason);
        }
        leaving.step = Leave::Settle;
        self.keep(&leaving)?;
        let cut = failed("The move was cut short, and undone.");
        settle(&self.service, &ready.client, &leaving, cut)
    }

    /// Says the move under way, as its destination says it is, making the environment the work
    /// needs there or not, the project's followers told when that changed.
    fn making_environment(&self, environment: bool) {
        let (worktree, id) = (&self.leaving.worktree, &self.leaving.id);
        let moving = MoveState::Moving { environment };
        let was = (self.service.moves.moving(worktree)).map(|underway| underway.state);
        if was.as_ref() != Some(&moving) && (self.service.moves).set(worktree, id, moving) {
            self.service.follows.changed(&self.found.project);
        }
    }

    /// What the destination is to receive of the move `leaving` between the hosts `names`
    /// names, whose work left as `sent`: with whether the work has an environment, and who
    /// commits here.
    fn coming(
        &self,
        leaving: &Leaving,
        names: &Names,
        sent: Sent,
        carried: bool,
    ) -> Result<Coming, Reason> {
        let failed = |detail: String| undone_here(&self.service, leaving, failed(detail));
        let key = (self.service.store.lock().key(&leaving.project).cloned())
            .ok_or_else(|| failed(not_listed(&leaving.project).message))?;
        let origin = (self.found.repo.remote_url()).map_err(|error| failed(error.message))?;
        let folder = (leaving.folder.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let parked =
            parked_hosts(&self.service, &leaving.folder).map_err(|error| failed(error.message))?;
        let environment = (self.found.repo.environment_at(&sent.work))
            .map_err(|error| failed(error.message))?
            .is_some();
        let identity = (self.found.repo.identity()).map(|(name, email)| Identity { name, email });
        Ok(Coming {
            id: leaving.id.clone(),
            name: wire::name(&leaving.project, &key),
            key,
            origin,
            worktree: leaving.worktree.clone(),
            folder,
            branch: leaving.branch.clone(),
            sent,
            carried,
            moves: leaving.moves,
            parked: parked_after(parked, names),
            environment,
            identity,
        })
    }

    /// Keeps `leaving` in the store before its step is taken; a move that can't be kept is
    /// undone here.
    fn keep(&self, leaving: &Leaving) -> Result<(), Reason> {
        let kept = self.service.store.lock().keep_leaving(leaving.clone());
        kept.map_err(|error| {
            let reason = failed(format!("Couldn't keep the move: {error}"));
            undone_here(&self.service, leaving, reason)
        })
    }
}

/// The hosts that hold a parked copy of a worktree once it moved between the hosts `names`
/// names, of those `parked` that hold one now: the one it leaves too, and not the one it moves
/// to, whose copy is current.
fn parked_after(mut parked: Vec<DeviceId>, names: &Names) -> Vec<DeviceId> {
    if !parked.contains(&names.from) {
        parked.push(names.from);
    }
    parked.retain(|host| *host != names.to);
    parked
}

/// Step 4: the worktree's work snapshotted under the move's refs, with the ignored files `files`
/// as one commit more.
fn snapshot(repo: &Repo, leaving: &Leaving, files: &[String]) -> Result<Sent, MoveError> {
    let snapshot = repo.snapshot(&leaving.folder, &leaving.id.0, files)?;
    Ok(wire::sent(snapshot))
}

/// Steps 5 to 7 as the destination takes them, from its answer `receiving` to `moves.receive`
/// on: asked again at once while it's receiving, which it answers once it no longer is, once it
/// begins or ends making the environment the work needs, which `making` hears, or after a while,
/// and after a wait growing as [`ASKING`] says while it can't be reached; until the move is
/// received, in the folder it's in there on a host of the system it says, or isn't, as the move
/// then ends.
fn received(
    client: &Client,
    id: &MoveId,
    receiving: Result<Reception, ClientError>,
    making: &dyn Fn(bool),
) -> Result<(PathBuf, System), Reason> {
    let mut backoff = ASKING;
    let mut answer = receiving;
    loop {
        match answer {
            Ok(Reception::Receiving { environment }) => {
                backoff.reset();
                making(environment);
            }
            Ok(Reception::Arrived { folder, system }) => return Ok((folder, system)),
            Ok(Reception::Refused { reason }) => return Err(reason),
            Ok(Reception::Failed { detail }) => return Err(failed(detail)),
            Err(ClientError::Failed(failure)) => return Err(failed(failure.message)),
            Err(error) => {
                log::info!("the move {id} isn't received yet: {error}");
                let _ = crossbeam_channel::after(backoff.next_wait()).recv();
            }
        }
        answer = client.reception(id);
    }
}

/// What a destination that didn't answer a step said, or why it couldn't.
fn unanswered(error: ClientError) -> Stop {
    match error {
        ClientError::Failed(failure) => Stop::Failure(failure),
        other => Stop::Unmovable(failed(other.to_string())),
    }
}
