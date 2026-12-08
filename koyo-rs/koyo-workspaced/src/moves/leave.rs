//! A move from this host (`docs/hosts.md` 4.3), as its source runs it on a thread of its own: it
//! waits until none of the worktree's chats is at work and holds them (steps 1 and 2), checks
//! what stops it on both hosts, stops the worktree's terminals (3), snapshots its work (4), has
//! the destination receive it (5-7), asking how that stands until it's received or isn't, hands
//! the chats over (8, `chats`), and turns it over (9).
//!
//! The store keeps the move from before it waits for the chats until the destination has
//! answered, each step written before it's taken. A move cancelled while it waits is let go of
//! here, and one that fails before the destination was asked to receive it is undone here alone:
//! its snapshot forgotten, the terminals it stopped left stopped, its hold of the chats released.
//! From there on the destination's answer to `moves.settle` decides (`settling`).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_gateway_control::DeviceId;
use koyo_git::{MoveError, Ref, Repo};
use koyo_workspace_control::{
    Checked, Client, ClientError, Coming, Head, MoveId, MoveState, Reason, Reception, Sent,
    Unmovable,
};

use super::settling::{asked, let_go, settle, undone_here};
use super::words::{self, Names};
use super::{Found, Stop, chats, pipe, reach};
use crate::agents::Hold;
use crate::record;
use crate::service::{Service, not_listed};
use crate::store::{Leave, Leaving};
use crate::wire;

/// How a worktree arrives on the destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arrival {
    First,
    Parked,
}

/// A move both hosts say can be made: the names it's said with, the destination's service, how
/// the worktree arrives there, and its branch.
pub(super) struct Ready {
    pub names: Names,
    pub client: Client,
    pub arrival: Arrival,
    pub branch: String,
}

impl Service {
    /// What a move of `found` to `to` would do, checked here and asked of `to`, or what stops
    /// it. Nothing changes.
    pub(super) fn ready(&self, found: &Found, to: DeviceId) -> Result<Ready, Stop> {
        let names = reach::names(&self.gateway, to, found.branch())?;
        if found.worktree.main {
            return Err(names.unmovable(Reason::MainCheckout).into());
        }
        let Head::Branch(branch) = &found.worktree.head else {
            return Err(names.unmovable(Reason::Detached).into());
        };
        let path = &found.worktree.path;
        if let Some(refusal) = found.repo.refusal(path).map_err(wire::git)? {
            return Err(names.unmovable(words::reason(refusal)).into());
        }
        let client = reach::reach(&self.gateway, to, &self.release, &names)?;
        let key = (self.store.lock().key(&found.project).cloned())
            .ok_or_else(|| not_listed(&found.project))?;
        let checked = client.check_move(&key, &found.worktree.id, branch);
        let (arrival, there) = match checked.map_err(|error| unanswered(&names, error))? {
            Checked::Refused { reason } => return Err(names.unmovable(reason).into()),
            Checked::Parked { tip } => (Arrival::Parked, tip),
            Checked::First { tip } => (Arrival::First, tip),
        };
        if let Some(there) = there {
            let here = (found.repo.tip(&Ref::Local(branch.clone()))).map_err(wire::git)?;
            let here = here.ok_or_else(|| names.failed(format!("{branch} has no commits yet.")))?;
            if !found.repo.contains(&here, &there).map_err(wire::git)? {
                return Err(names.unmovable(Reason::BranchAhead).into());
            }
        }
        Ok(Ready {
            names,
            client,
            arrival,
            branch: branch.clone(),
        })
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
            Ok(false) => {
                let_go(&self.service, &self.leaving);
                return;
            }
            Err(unmovable) => Err(undone_here(&self.service, &self.leaving, unmovable)),
        };
        let id = &self.leaving.id;
        if let Err(unmovable) = &made {
            log::info!("the move {id} wasn't made: {}", unmovable.message);
        }
        self.service.moves.end(&self.leaving.worktree, id, made);
        self.service.follows.changed(&self.found.project);
    }

    /// Steps 1 and 2: waits until none of the worktree's chats is at work, the project's
    /// followers told how many are as they finish, and holds them so no turn starts until the
    /// move ends, at once when none is; then goes on unless the move was cancelled meanwhile.
    /// Whether it goes on.
    fn wait(&self, hold: &Hold) -> Result<bool, Unmovable> {
        let (worktree, id) = (&self.leaving.worktree, &self.leaving.id);
        let waits = |chats| {
            if (self.service.moves).set(worktree, id, super::waiting(chats)) {
                self.service.follows.changed(&self.found.project);
            }
        };
        let branch = &self.leaving.branch;
        let taken = hold
            .take(waits)
            .map_err(|failure| words::stopped(branch, &failure.message))?;
        let going = taken && (self.service.moves).set(worktree, id, MoveState::Moving);
        if going {
            self.service.follows.changed(&self.found.project);
        }
        Ok(going)
    }

    /// Steps 3 and 4, from the checks on, each kept in the store before it's taken, then the
    /// rest.
    fn go(&self, hold: &Hold) -> Result<(), Unmovable> {
        let found = &self.found;
        let to = self.leaving.to;
        let ready = (self.service.ready(found, to)).map_err(|stop| {
            undone_here(&self.service, &self.leaving, stopped(&found.branch(), stop))
        })?;
        let names = &ready.names;
        let mut leaving = self.leaving.clone();
        leaving.branch.clone_from(&ready.branch);
        leaving.step = Leave::Stop;
        self.keep(&leaving, names)?;
        if let Err(failure) = self.service.terminals.stop_in(&leaving.folder) {
            return Err(undone_here(&self.service, &leaving, names.said(failure)));
        }
        leaving.step = Leave::Snapshot;
        self.keep(&leaving, names)?;
        let files = match ready.arrival {
            Arrival::First => &self.files[..],
            Arrival::Parked => &[],
        };
        let sent = match snapshot(&found.repo, &leaving, files) {
            Ok(sent) => sent,
            Err(error) => return Err(undone_here(&self.service, &leaving, names.git(error))),
        };
        let coming = self.coming(&leaving, sent.clone(), !files.is_empty())?;
        let fetch = leaving.id.fetch();
        let pack = pipe::serve_pack(&self.service, to, found.repo.clone(), &fetch);
        if let Err(error) = pack {
            let failed = names.failed(format!("Couldn't reach {}: {error}", names.there));
            return Err(undone_here(&self.service, &leaving, failed));
        }
        leaving.step = Leave::Send;
        leaving.sent = Some(sent);
        self.keep(&leaving, names)?;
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
    ) -> Result<(), Unmovable> {
        let (names, id, to) = (&ready.names, leaving.id.clone(), leaving.to);
        let receiving = ready.client.receive_move(coming);
        let (folder, system) = match received(&ready.client, names, &id, receiving) {
            Ok(there) => there,
            Err(failed) => return settle(&self.service, &ready.client, &leaving, failed),
        };
        log::info!("the move {id} arrived in {}", folder.display());
        leaving.step = Leave::HandOver;
        self.keep(&leaving, names)?;
        let arrival = chats::arrival(names, &leaving.folder, (&folder, &system), files);
        if let Err(failure) = chats::hand_over(&self.service, hold, to, &arrival) {
            let failed = names.said(failure);
            return settle(&self.service, &ready.client, &leaving, failed);
        }
        leaving.step = Leave::TurnOver;
        self.keep(&leaving, names)?;
        if let Err(error) = ready.client.turn_over(&id) {
            let failed = unanswered(names, error);
            return settle(&self.service, &ready.client, &leaving, failed);
        }
        leaving.step = Leave::Settle;
        self.keep(&leaving, names)?;
        let cut = names.failed("The move was cut short, and undone.");
        settle(&self.service, &ready.client, &leaving, cut)
    }

    /// What the destination is to receive of the move `leaving`, whose work left as `sent`.
    fn coming(&self, leaving: &Leaving, sent: Sent, carried: bool) -> Result<Coming, Unmovable> {
        let failed = |detail: String| {
            let unmovable = words::stopped(&leaving.branch, &detail);
            undone_here(&self.service, leaving, unmovable)
        };
        let key = (self.service.store.lock().key(&leaving.project).cloned())
            .ok_or_else(|| failed(not_listed(&leaving.project).message))?;
        let origin = (self.found.repo.remote_url()).map_err(|error| failed(error.message))?;
        let folder = (leaving.folder.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let here =
            reach::this_device(&self.service.gateway).map_err(|error| failed(error.message))?;
        let parked = parked_after(&leaving.folder, here, leaving.to).map_err(failed)?;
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
            parked,
        })
    }

    /// Keeps `leaving` in the store before its step is taken; a move that can't be kept is
    /// undone here.
    fn keep(&self, leaving: &Leaving, names: &Names) -> Result<(), Unmovable> {
        let kept = self.service.store.lock().keep_leaving(leaving.clone());
        kept.map_err(|error| {
            let failed = names.failed(format!("Couldn't keep the move: {error}"));
            undone_here(&self.service, leaving, failed)
        })
    }
}

/// The hosts that hold a parked copy of the worktree at `folder` once it's current on `to`, as
/// its record says they do now: this host, `here`, too, and `to` no longer, whose copy is current.
fn parked_after(folder: &Path, here: DeviceId, to: DeviceId) -> Result<Vec<DeviceId>, String> {
    let git_dir = koyo_git::git_dir(folder).map_err(|error| error.message)?;
    let record = record::existing(&git_dir).map_err(|error| error.to_string())?;
    let mut parked = record.map(|record| record.parked).unwrap_or_default();
    if !parked.contains(&here) {
        parked.push(here);
    }
    parked.retain(|host| *host != to);
    Ok(parked)
}

/// Step 4: the worktree's work snapshotted under the move's refs, with the ignored files `files`
/// as one commit more.
fn snapshot(repo: &Repo, leaving: &Leaving, files: &[String]) -> Result<Sent, MoveError> {
    let snapshot = repo.snapshot(&leaving.folder, &leaving.id.0)?;
    repo.carry(&leaving.folder, &leaving.id.0, files)?;
    Ok(wire::sent(snapshot))
}

/// Steps 5 to 7 as the destination takes them, from its answer `receiving` to `moves.receive`
/// on: asked how they stand until the move is received, in the folder it's in there on a host
/// of the system it says, or isn't, as the move then ends.
fn received(
    client: &Client,
    names: &Names,
    id: &MoveId,
    receiving: Result<Reception, ClientError>,
) -> Result<(PathBuf, String), Unmovable> {
    let mut answer = Some(receiving);
    asked(|| {
        let reception = answer.take().unwrap_or_else(|| client.reception(id));
        match reception {
            Ok(Reception::Receiving) => None,
            Ok(Reception::Arrived { folder, system }) => Some(Ok((folder, system))),
            Ok(Reception::Refused { reason }) => Some(Err(names.unmovable(reason))),
            Ok(Reception::Failed { detail }) => Some(Err(names.failed(detail))),
            Err(ClientError::Failed(failure)) => Some(Err(names.said(failure))),
            Err(error) => {
                log::info!("the move {id} isn't received yet: {error}");
                None
            }
        }
    })
}

/// What a destination that didn't answer a step said, or why it couldn't.
fn unanswered(names: &Names, error: ClientError) -> Unmovable {
    match error {
        ClientError::Failed(failure) => names.said(failure),
        other => names.failed(other.to_string()),
    }
}

/// What stopped a move before its first step, worded.
fn stopped(branch: &str, stop: Stop) -> Unmovable {
    match stop {
        Stop::Unmovable(unmovable) => unmovable,
        Stop::Failure(failure) => words::stopped(branch, &failure.message),
    }
}
