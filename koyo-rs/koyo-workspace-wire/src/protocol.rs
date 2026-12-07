//! The frames of a connection to the workspace service (`docs/remote.md` 7.2): JSON lines, one
//! frame a line, each an object tagged by `type` with camelCase fields, as the app's control
//! socket's are (`koyo_frame::lines`).
//!
//! The client says [`Hello`]; the service answers [`ServerFrame::Welcome`], or, when the two
//! speak different protocols, [`ServerFrame::Behind`] and hangs up. The hello and both answers
//! keep their form whatever the protocol, so a side that is behind can always be told (5.5).
//! Then each [`ClientFrame::Call`] is answered by a [`ServerFrame::Result`] or a
//! [`ServerFrame::Error`] with the call's `id`; the host's projects followed send
//! [`ServerFrame::Projects`] each time one is added or removed, and a project followed
//! [`ServerFrame::Worktrees`] each time its list changes, until the connection ends.

use std::fmt;
use std::path::PathBuf;

use koyo_frame::Behind;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Followed, Loss, Prefix, Projects, Start, WorktreeId};

/// The protocol this crate speaks; a service speaks exactly one, and works with a client of the
/// same. It changes when what's on the wire changes.
pub const PROTOCOL: u32 = 3;
/// The service's build, in [`Welcome::daemon`]: the app has its own service of another build
/// restarted for its own; a host's is the host's. Any change to what the service runs bumps it
/// (`script/daemon-version`).
pub const DAEMON_VERSION: u32 = 6;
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
    /// Makes a worktree called `name` of `project` in the host's worktrees folder:
    /// [`crate::Created`]. Its followers are sent the new list.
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
    /// list.
    #[serde(rename = "worktrees.remove")]
    RemoveWorktree {
        project: PathBuf,
        worktree: WorktreeId,
        loss: Loss,
        #[serde(rename = "deleteBranch")]
        delete_branch: bool,
    },
    /// The host's home, shell, data folder and worktrees folder: [`crate::Facts`].
    #[serde(rename = "host.facts")]
    HostFacts,
    /// Puts new worktrees in `dir`, each project's in a folder of its own, or, with none, in
    /// the host's default. Answers `{}`.
    #[serde(rename = "host.setWorktreesDir")]
    SetWorktreesDir { dir: Option<PathBuf> },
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
    /// Doing it would lose more than the caller was shown: it's to look again first.
    Refused,
    /// The host failed at its own part, as writing the service's files.
    Internal,
}

#[cfg(test)]
mod tests;
