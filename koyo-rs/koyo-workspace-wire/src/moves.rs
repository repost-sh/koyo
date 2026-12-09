//! What a move of a worktree to another host takes and gives (`docs/hosts.md` 4): the window's
//! questions to the host the worktree is current on, and what that host, the source, asks of the
//! host it moves to, the destination, as a client of its workspace service through the gateway.
//! In their wire form: camelCase, a choice among kinds tagged by `kind`.

use std::fmt;
use std::path::PathBuf;

use koyo_agent_wire::protocol::moves::Chat;
use koyo_gateway_wire::{DeviceId, System};
use serde::{Deserialize, Serialize};

use crate::cloud::Readiness;
use crate::model::{Identity, Key, Terminal, WorktreeId};

/// A move, by the id the source gave it, which both hosts keep it under until it's settled.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MoveId(pub String);

impl MoveId {
    /// The fetch of the move's commits, by the move's id.
    pub fn fetch(&self) -> FetchId {
        FetchId(self.0.clone())
    }
}

impl fmt::Display for MoveId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A fetch of commits from one host's repository into another's, over the pipe between their
/// services that only the host serving it opens (`docs/hosts.md` H8,
/// `crate::ClientFrame::Pack`): a move's, by the move's id, or a new worktree's base, by an id
/// of its own.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FetchId(pub String);

impl fmt::Display for FetchId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A worktree's move as its source says it, while there's one to say: where it goes, and how
/// it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moving {
    pub to: DeviceId,
    pub state: MoveState,
}

impl Moving {
    /// Whether it's under way, past its wait: its source may park the worktree, and list it no
    /// more, before its destination lists it, so a list keeps it where it was meanwhile
    /// (`crate::current`).
    pub fn under_way(&self) -> bool {
        matches!(self.state, MoveState::Moving { .. })
    }
}

/// How a move stands (`docs/hosts.md` 6.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MoveState {
    /// It waits for the worktree's chats to finish, and can be cancelled: how many are at work,
    /// as the agent host says while they finish.
    Waiting { chats: u32 },
    /// It's under way; `environment` while its destination makes the environment the work
    /// needs there (`docs/cloud.md` 3.6), the chats still held.
    Moving { environment: bool },
    /// It couldn't be made, and was undone: why, which each client words (`crate::words`).
    Failed { reason: Reason },
}

/// What stops a move (`docs/hosts.md` 4.6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Reason {
    /// It's a main checkout, which never moves.
    MainCheckout,
    /// No branch is checked out in it.
    Detached,
    /// The destination can't be reached.
    Offline,
    /// One of the two hosts speaks an older protocol: the one that must update, the destination
    /// or the host the worktree is current on, and the release it needs.
    Behind {
        host: DeviceId,
        needs: String,
    },
    /// The destination has no git, and takes no work (`docs/hosts.md` H13).
    NoGit,
    /// The destination is a server whose Cloud isn't ready, as `readiness` says.
    NotReady {
        readiness: Readiness,
    },
    /// The destination is a server, where a worktree is a container, and the worktree has no
    /// `.koyo/` environment (`docs/cloud.md` 3.6).
    NoEnvironment,
    /// An operation git stops part way through is under way in it.
    UnderWay {
        operation: Operation,
    },
    Submodules,
    LfsFiles,
    /// On a first arrival, the destination has the branch with commits the source lacks.
    BranchAhead,
    /// On a first arrival, the destination has the branch checked out in another worktree.
    BranchOpen,
    /// The destination's parked copy changed after the work left it: its changes can be
    /// discarded (`moves.discard`).
    ParkedChanged,
    /// It's moving already.
    Moving,
    /// It failed part way, in what git or the host said, and was undone.
    Failed {
        detail: String,
    },
}

/// An operation git stops part way through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

/// `moves.ask`'s answer: what a move of a worktree would take, and how it would go to each
/// other host of the pool; or why it can't be made to any.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Asked {
    /// The worktree's chats, each with whether it's at work, which the move waits for
    /// (`docs/hosts.md` 4.3, step 1), as its host's agent host says; the terminals that would
    /// stop, by name; and each other host of the pool, with how the worktree would arrive there
    /// or what stops it.
    Movable {
        chats: Vec<Chat>,
        terminals: Vec<Terminal>,
        destinations: Vec<Destination>,
    },
    Unmovable { reason: Reason },
}

/// Another host of the pool, as a move of a worktree there would go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    pub host: DeviceId,
    pub going: Going,
}

/// How a move of a worktree to a host would go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Going {
    /// It can be made, and arrives as `arrival` says.
    Arrives { arrival: Arriving },
    /// What there, or between the two hosts, stops it.
    Stopped { reason: Reason },
}

/// How a worktree would arrive on the destination.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Arriving {
    /// For the first time: with the ignored files offered to come along (`docs/hosts.md` 4.4).
    First { files: Vec<OfferedFile> },
    /// To the copy it left parked there, which keeps its own ignored files.
    Parked,
}

/// An ignored file a first arrival offers to bring along.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedFile {
    /// Its path in the worktree.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
}

/// `moves.start`'s answer: the move under way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    #[serde(rename = "move")]
    pub id: MoveId,
}

/// `moves.check`'s answer, on the destination: how the worktree would arrive there, or what
/// there stops it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Checked {
    /// For the first time: where the branch is there, if it is, for the source to tell whether
    /// it has commits the source lacks.
    First {
        tip: Option<String>,
    },
    /// To the copy parked there, which holds what left it. When the work is on another branch
    /// than the copy was parked on, where that branch is there, if it is, for the source to tell
    /// whether it has commits the source lacks.
    Parked {
        tip: Option<String>,
    },
    Refused {
        reason: Reason,
    },
}

/// A worktree's work as it left the source (`koyo_git::Snapshot`): its branch's tip, and what
/// was staged and in its working tree as commits on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    pub tip: String,
    pub staged: Option<String>,
    pub work: String,
}

/// What a destination is to receive (`moves.receive`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coming {
    #[serde(rename = "move")]
    pub id: MoveId,
    /// The project's key, and its name and remote URL at the source, for a repository the
    /// destination makes when it has none.
    pub key: Key,
    pub name: String,
    pub origin: Option<String>,
    pub worktree: WorktreeId,
    /// What the worktree is called, which the checkout a first arrival makes is named after: its
    /// checkout's folder's name on a host, `fix-login`, and the name its container keeps on a
    /// server, never the container's own (`docs/cloud.md` C11).
    pub called: String,
    pub branch: String,
    pub sent: Sent,
    /// Whether ignored files come along, carried in the fetch.
    pub carried: bool,
    /// How many moves the worktree had made before this one.
    pub moves: u32,
    /// The hosts that hold a parked copy of the worktree once it's current on the destination:
    /// those the source's record names, and the source, but not the destination (6.5).
    pub parked: Vec<DeviceId>,
    /// Whether the work as it left has an environment, `.koyo/koyo.yml`, which a server needs.
    pub environment: bool,
    /// Who commits in the source's repository, which a container the work arrives in commits
    /// as (`docs/cloud.md` 3.3).
    pub identity: Option<Identity>,
}

/// How a move stands on its destination: `moves.receive`'s answer, given at once, and
/// `moves.reception`'s, given once receiving ends or after a while it goes on, which its source
/// asks again at once until the move is received or isn't.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Reception {
    /// It's being received; `environment` while the environment the work needs is made there,
    /// which its answer says as soon as that begins or ends.
    Receiving { environment: bool },
    /// It's there, in this folder, on a host of this system, as `macOS` or `Linux`, kept from
    /// every listing until it turns over: where the chats that come with it are told it is.
    Arrived { folder: PathBuf, system: System },
    /// What there stopped it, found before anything there changed or undone since.
    Refused { reason: Reason },
    /// It failed there, as `detail` says, and what it did there is undone, or is once it's
    /// settled.
    Failed { detail: String },
}

/// `moves.settle`'s answer: whether the destination has the worktree whole, current there, or
/// undid what it had of the move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub whole: bool,
}

/// `worktrees.copies`'s answer, of a worktree current on the host asked (`docs/hosts.md` 6.5):
/// the other hosts of the pool that hold a parked copy of it, as its record says, split by
/// whether they're online. Removing it removes the copies of those that are at once, and those
/// of the others, to which it's owed, when each is back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copies {
    pub parked: Vec<DeviceId>,
    pub owed: Vec<DeviceId>,
}
