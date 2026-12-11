//! The frames of a connection to the workspace service (`docs/remote.md` 7.2): JSON lines, one
//! frame a line, each an object tagged by `type` with camelCase fields, as the app's control
//! socket's are (`koyo_frame::lines`).
//!
//! The client says [`Hello`]; the service answers [`ServerFrame::Welcome`], or, when the two
//! speak different protocols, [`ServerFrame::Behind`] and hangs up. The hello and both answers
//! keep their form whatever the protocol, so a side that is behind can always be told (5.5).
//! Then each [`ClientFrame::Call`] is answered by a [`ServerFrame::Result`] or a
//! [`ServerFrame::Error`] with the call's `id`; the host's projects followed send
//! [`ServerFrame::Projects`] each time one is added or removed, a project followed
//! [`ServerFrame::Worktrees`] each time its list changes, Cloud on the host followed
//! [`ServerFrame::Cloud`] each time it changes, and a worktree's environment followed
//! [`ServerFrame::Environment`] each time it changes, until the connection ends.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use koyo_frame::Behind;
use koyo_gateway_wire::DeviceId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cloud::Cloud;
use crate::environment::FollowedEnvironment;
use crate::model::{Followed, Key, Loss, Prefix, Projects, Ref, Signature, Start, WorktreeId};
use crate::moves::{Coming, FetchId, MoveId};

/// The protocol this crate speaks; a service speaks exactly one, and works with a client of the
/// same. It changes when what's on the wire changes.
pub const PROTOCOL: u32 = 11;
/// The service's build, in [`Welcome::daemon`]: the app has its own service of another build
/// restarted for its own; a host's is the host's. Any change to what the service runs bumps it
/// (`script/daemon-version`).
pub const DAEMON_VERSION: u32 = 39;
/// The longest `moves.reception` waits for receiving to end before it answers that it goes
/// on: well under the client's [`crate::client::REQUEST_TIMEOUT`].
pub const RECEPTION_WAIT: Duration = Duration::from_secs(30);
/// The longest frame a client may send.
pub const MAX_CLIENT_FRAME: usize = 1 << 20;
/// The longest frame the service may send: room for a repository of many thousand branches.
pub const MAX_SERVER_FRAME: usize = 16 << 20;

/// What a side speaks: the client's first frame, and what the service says of itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    /// The release of Koyo it came with.
    pub release: String,
}

impl Hello {
    /// This crate's protocol, as Koyo's `release` speaks it.
    pub fn new(release: impl Into<String>) -> Hello {
        Hello {
            protocol: PROTOCOL,
            release: release.into(),
        }
    }
}

/// The service's answer to a hello in its protocol.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol: u32,
    /// The release of Koyo the service came with.
    pub release: String,
    /// Its build, [`DAEMON_VERSION`], which only the app compares, with its own service's.
    pub daemon: u32,
}

/// An operation, by its `op`, and what it's given. Each project is named by its main checkout,
/// one of the host's projects, and each of its worktrees by its id there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum Request {
    /// The host's projects, in order: [`crate::Projects`].
    #[serde(rename = "projects.list")]
    ListProjects,
    /// As `projects.list`, then a [`ServerFrame::Projects`] each time a project is added or
    /// removed, by any client, until the connection ends.
    #[serde(rename = "projects.follow")]
    FollowProjects,
    /// Adds the repository `path` is in, by its main checkout, last; one already there stays
    /// where it is: [`crate::Added`].
    #[serde(rename = "projects.add")]
    AddProject { path: PathBuf },
    /// Takes `project` off the list, ending every follow of it; its files and worktrees stay.
    /// Nothing to take off is done already. Answers `{}`.
    #[serde(rename = "projects.remove")]
    RemoveProject { project: PathBuf },
    /// `project`'s worktrees: [`crate::Listing`].
    #[serde(rename = "worktrees.list")]
    ListWorktrees { project: PathBuf },
    /// As `worktrees.list`, then a [`ServerFrame::Worktrees`] each time the list changes, until
    /// the connection ends or the project is removed.
    #[serde(rename = "worktrees.follow")]
    FollowWorktrees { project: PathBuf },
    /// What new worktrees of `project` start from, and what their branches go under, `prefix`
    /// naming it: [`crate::Bases`].
    #[serde(rename = "branches.list")]
    ListBranches { project: PathBuf, prefix: Prefix },
    /// Makes a worktree called `name` of `project` in the host's worktrees folder; on a server,
    /// in a container of its own (`docs/cloud.md` 3.2), whose making goes on once this answers,
    /// each step said on its listing (`Worktree::container`): [`crate::Created`]. Its followers
    /// are sent the new list.
    #[serde(rename = "worktrees.create")]
    CreateWorktree {
        project: PathBuf,
        name: String,
        start: Start,
    },
    /// What removing the worktree `worktree` of `project` would lose, and the terminals that run
    /// in it: [`crate::Inspected`].
    #[serde(rename = "worktrees.inspect")]
    InspectWorktree {
        project: PathBuf,
        worktree: WorktreeId,
    },
    /// Stops the terminals that run in the worktree `worktree` of `project` and removes it, and
    /// its branch when `deleteBranch`, as long as that loses no more than `loss`, what
    /// `worktrees.inspect` said when the person was asked; refused with [`Code::Refused`], and
    /// nothing stopped, when more would go: [`crate::Removed`]. Its followers are sent the new
    /// list. Its parked copies go too (`docs/hosts.md` 6.5): each host its record says holds
    /// one is told (`moves.removeParked`), at once when it's online, else when it's back.
    /// Refused with [`Code::Moving`] while a move of it waits or is under way.
    #[serde(rename = "worktrees.remove")]
    RemoveWorktree {
        project: PathBuf,
        worktree: WorktreeId,
        loss: Loss,
        #[serde(rename = "deleteBranch")]
        delete_branch: bool,
    },
    /// Which other hosts of the pool hold a parked copy of the worktree `worktree` of `project`,
    /// as its record says, online or not: [`crate::Copies`].
    #[serde(rename = "worktrees.copies")]
    WorktreeCopies {
        project: PathBuf,
        worktree: WorktreeId,
    },
    /// Makes a worktree called `name` of the project known by `key` in the host's worktrees
    /// folder, its base read on the host `from`, one that has the project (`docs/hosts.md` 6.4):
    /// as `worktrees.create` does in the host's repository of the project when it has one; else
    /// in a repository it makes for it, as a move's first arrival does (3.3), once `start`'s
    /// commits are fetched from `from` (H8, `projects.send`): [`crate::CreatedIn`]. On a server
    /// it's made in a container of its own, as `worktrees.create` makes one there, with `files`,
    /// ignored files of the project's main checkout on `from` that `projects.offered` offered
    /// (`docs/cloud.md` C7), written into its checkout. The projects' followers hear a project
    /// it makes.
    #[serde(rename = "worktrees.createFrom")]
    CreateWorktreeFrom {
        key: Key,
        name: String,
        start: Start,
        from: DeviceId,
        files: Vec<String>,
    },
    /// Of a new worktree on another host, asked by that host, `to`: opens the connection its
    /// fetch of commits of the project known by `key` goes over, the fetch `fetch`
    /// ([`ClientFrame::Pack`]), which brings `files` along, ignored files of the project's main
    /// checkout here, and says the project's name, remote and who commits here:
    /// [`crate::Sending`].
    #[serde(rename = "projects.send")]
    SendProject {
        key: Key,
        to: DeviceId,
        fetch: FetchId,
        files: Vec<String>,
    },
    /// The files git ignores in `project`'s main checkout that a new worktree in Cloud offers
    /// to take along, as a move's first arrival offers its own (`docs/hosts.md` 4.4):
    /// [`crate::Offered`].
    #[serde(rename = "projects.offered")]
    OfferedFiles { project: PathBuf },
    /// Stops and starts the container of the worktree `worktree` of `project`, the project's
    /// environment made again from its checkout's `.koyo/` and `start` run (`docs/cloud.md`
    /// 3.5), its row saying it's starting until it runs or its start failed. Refused with
    /// [`Code::Refused`] while its making or its start runs. Answers `{}`.
    #[serde(rename = "worktrees.restart")]
    RestartContainer {
        project: PathBuf,
        worktree: WorktreeId,
    },
    /// Takes the making of the container of the worktree `worktree` of `project` from the step
    /// that failed, or runs the start of a made one whose start failed again (**Try Again**,
    /// `docs/cloud.md` 6.1). Refused with [`Code::Refused`] while a step of its making runs.
    /// Answers `{}`.
    #[serde(rename = "worktrees.tryAgain")]
    TryContainerAgain {
        project: PathBuf,
        worktree: WorktreeId,
    },
    /// Sets up the environment of the project known by `key` (`docs/cloud.md` 4.2): makes its
    /// worktree `environment` on a server, on the branch [`crate::ENVIRONMENT_BRANCH`] made from
    /// `base`, in a container copied from the project's empty environment, as
    /// `worktrees.createFrom` makes one from `from` with `files`: [`crate::CreatedIn`].
    #[serde(rename = "worktrees.setUp")]
    SetUpEnvironment {
        key: Key,
        base: Ref,
        from: DeviceId,
        files: Vec<String>,
    },
    /// Follows what the checkout of the worktree `worktree` of `project` has in `.koyo/`, and
    /// its save: a [`ServerFrame::Environment`] with what it has now, as soon as it's read, the
    /// cheap parts before the slow, then one each time either changes, until the connection ends.
    /// Answered `{}`, every state of it said in frames, so they come in order.
    #[serde(rename = "environment.follow")]
    FollowEnvironment {
        project: PathBuf,
        worktree: WorktreeId,
    },
    /// Saves the environment the checkout of the worktree `worktree` of `project` has in
    /// `.koyo/` (`docs/cloud.md` 4.2 step 5): makes it from scratch, then a container from it,
    /// where `install` and `start` run; when both succeed, commits `.koyo/` on its branch, by
    /// `by`, whom git commits as in the project's checkout on the host asking, and has the host
    /// `to` take that branch (`branches.take`). Its followers hear each step. Refused with
    /// [`Code::Refused`] while the worktree's making or a save of it runs. Answers `{}`.
    #[serde(rename = "environment.save")]
    SaveEnvironment {
        project: PathBuf,
        worktree: WorktreeId,
        to: DeviceId,
        by: Signature,
    },
    /// Of an environment saved on the server `from`: fetches its branch `branch` of the project
    /// known by `key` from there into this host's repository of the project, as that branch,
    /// unless git refuses it, in its own words, as it does a branch that isn't a fast-forward or
    /// one checked out here. Answers `{}`.
    #[serde(rename = "branches.take")]
    TakeBranch {
        key: Key,
        from: DeviceId,
        branch: String,
    },
    /// The host's home, shell, data folder and worktrees folder, its git and system, and Cloud
    /// on it: [`crate::Facts`].
    #[serde(rename = "host.facts")]
    HostFacts,
    /// Cloud on the host now, [`crate::Cloud`], then a [`ServerFrame::Cloud`] each time it
    /// changes, as each step of its preparation does, until the connection ends.
    #[serde(rename = "cloud.follow")]
    FollowCloud,
    /// Prepares the host for Cloud again from its start, as **Try Again** asks
    /// (`docs/cloud.md` 6.6), unless it's being prepared or isn't Linux. Its followers hear each
    /// step. Answers `{}`.
    #[serde(rename = "cloud.prepare")]
    PrepareCloud,
    /// Puts new worktrees in `dir`, each project's in a folder of its own, or, with none, in
    /// the host's default. Answers `{}`.
    #[serde(rename = "host.setWorktreesDir")]
    SetWorktreesDir { dir: Option<PathBuf> },
    /// What moving the worktree `worktree` of `project` would take, and how it would go to
    /// each other host of the pool, asking each what only it knows; or why it can't be made to
    /// any: [`crate::Asked`]. Nothing changes.
    #[serde(rename = "moves.ask")]
    AskMove {
        project: PathBuf,
        worktree: WorktreeId,
    },
    /// Moves the worktree `worktree` of `project` to the host `to` (`docs/hosts.md` 4.3), with
    /// `files`, ignored files `moves.ask` offered, on a first arrival: [`crate::Started`]. The
    /// project's followers hear its move as it stands (`Worktree::moving`).
    #[serde(rename = "moves.start")]
    StartMove {
        project: PathBuf,
        worktree: WorktreeId,
        to: DeviceId,
        files: Vec<String>,
    },
    /// Cancels the move of the worktree `worktree` of `project` while it waits; refused with
    /// [`Code::Refused`] once it's under way. Answers `{}`.
    #[serde(rename = "moves.cancel")]
    CancelMove {
        project: PathBuf,
        worktree: WorktreeId,
    },
    /// Discards what changed in this host's parked copy of the worktree `worktree` of the
    /// project known by `key` since the work left it, so the work can come back to it. Answers
    /// `{}`.
    #[serde(rename = "moves.discard")]
    DiscardParkedChanges { key: Key, worktree: WorktreeId },
    /// Of a worktree removed on another host: removes this host's parked copy of it, and its
    /// branch when `deleteBranch`, as removing a worktree does; nothing when it holds none.
    /// Refused with [`Code::Refused`] while a move of it to here isn't settled. Answers `{}`.
    #[serde(rename = "moves.removeParked")]
    RemoveParked {
        key: Key,
        worktree: WorktreeId,
        #[serde(rename = "deleteBranch")]
        delete_branch: bool,
    },
    /// Of a move to this host, asked by its source: how the worktree `worktree` of the project
    /// known by `key`, on `branch`, with an environment or not, would arrive here, or what here
    /// stops it: [`crate::Checked`].
    #[serde(rename = "moves.check")]
    CheckMove {
        key: Key,
        worktree: WorktreeId,
        branch: String,
        environment: bool,
    },
    /// Of a move to this host, asked by its source: starts fetching the move's commits from
    /// it, making the worktree's checkout or bringing its parked copy forward, and writing the
    /// ignored files that came along, the checkout kept from every listing until the move turns
    /// over. Answers at once how it stands, [`crate::Reception`]: receiving, unless what's here
    /// stops it.
    #[serde(rename = "moves.receive")]
    ReceiveMove { coming: Box<Coming> },
    /// Of a move to this host, asked by its source while it's received: how receiving the move
    /// `move` stands, [`crate::Reception`], answered once receiving it ends, or after
    /// [`RECEPTION_WAIT`] while it goes on, so its source asks again at once; failed when this
    /// host stopped part way, or knows no such move.
    #[serde(rename = "moves.reception")]
    ReceptionOf {
        #[serde(rename = "move")]
        id: MoveId,
    },
    /// Of a move to this host, asked by its source once the worktree is received: records it
    /// current here, with one move more. Answers `{}`.
    #[serde(rename = "moves.turnOver")]
    TurnOver {
        #[serde(rename = "move")]
        id: MoveId,
    },
    /// Of a move to this host, asked by its source to end it: whole when this host's copy of
    /// the worktree `worktree` has made more than `moves` moves, as it has once the move turned
    /// over here, the move's refs then removed; else what this host had of the move undone:
    /// [`crate::Settled`]. Refused while the move is received.
    #[serde(rename = "moves.settle")]
    SettleMove {
        #[serde(rename = "move")]
        id: MoveId,
        worktree: WorktreeId,
        moves: u32,
    },
}

/// Frames a client sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClientFrame {
    /// Opens the connection.
    Hello(Hello),
    /// Calls an operation.
    Call {
        /// Echoed in the answer; unique among the connection's calls.
        id: u64,
        #[serde(flatten)]
        request: Request,
    },
    /// Said by the host whose commits this host fetches, a move's source or the host a new
    /// worktree's base is read on, as the first frame after the hello on a connection of its
    /// own: the connection the fetch `fetch` goes over (`docs/hosts.md` H8). Answered
    /// [`ServerFrame::Fetching`] once this host's fetch joins it ([`ClientFrame::Join`]), then
    /// it carries git's own bytes both ways until the fetch is done.
    Pack { fetch: FetchId },
    /// Said by this host's own fetch, through the program that is its connection, as the first
    /// frame after the hello: joins it to the connection of the fetch `fetch`
    /// ([`ClientFrame::Pack`]), with the `GIT_PROTOCOL` the fetch asks for. Answered
    /// [`ServerFrame::Joined`], then it carries git's own bytes both ways.
    Join {
        fetch: FetchId,
        protocol: Option<String>,
    },
}

/// Frames the service sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ServerFrame {
    /// Accepts the hello.
    Welcome(Welcome),
    /// Refuses a hello in another protocol, saying what the service speaks, its protocol and
    /// the release it came with, and which side is behind; then hangs up.
    Behind {
        protocol: u32,
        release: String,
        #[serde(flatten)]
        behind: Behind,
    },
    /// A call's answer, as its operation names it.
    Result { id: u64, output: Value },
    /// A call failed (with its `id`), or a frame was refused (without one, and the service
    /// hangs up).
    Error {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u64>,
        error: Failure,
    },
    /// A project was added to the host's projects, which the connection follows, or removed:
    /// they are these now, in order.
    Projects(Projects),
    /// A followed project's worktrees changed.
    Worktrees(Followed),
    /// Cloud on the host, which the connection follows, changed: it is this now.
    Cloud(Cloud),
    /// A followed worktree's environment changed: it is this now.
    Environment(Box<FollowedEnvironment>),
    /// The fetch joined the connection it goes over ([`ClientFrame::Pack`]), asking for this
    /// `GIT_PROTOCOL`: git's own bytes follow.
    Fetching { protocol: Option<String> },
    /// The fetch's connection is joined to the one it goes over ([`ClientFrame::Join`]): git's
    /// own bytes follow.
    Joined,
}

impl ServerFrame {
    /// The answer to call `id`.
    pub fn answer(id: u64, result: Result<Value, Failure>) -> ServerFrame {
        match result {
            Ok(output) => ServerFrame::Result { id, output },
            Err(error) => ServerFrame::Error {
                id: Some(id),
                error,
            },
        }
    }
}

/// Why a call failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub code: Code,
    /// What went wrong, as a person reads it.
    pub message: String,
}

impl Failure {
    pub fn new(code: Code, message: impl Into<String>) -> Failure {
        Failure {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// What kind of failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Code {
    /// Git refused or failed, in its own words.
    Git,
    /// The project named isn't one of the host's, or the worktree named isn't one of its.
    NotFound,
    /// The frame or what it gives doesn't read, as a path that isn't absolute.
    Invalid,
    /// Doing it would lose more than the caller was shown: it's to look again first; or a
    /// move is past the point it could be; or the host has no git, and takes no work.
    Refused,
    /// The worktree is moving, or waits to: it can't be removed until the move ends, and while
    /// it waits the person cancels it first. Each client says which from the move as it hears
    /// it, as [`crate::MoveState::unremovable`] words it.
    Moving,
    /// The host failed at its own part, as writing the service's files.
    Internal,
}

#[cfg(test)]
mod tests;
