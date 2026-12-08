//! The moves the store keeps until they're settled (`moves.json`, `docs/hosts.md` 4.3): on the
//! source, each from before it waits for the worktree's chats until the destination answered and
//! its hold of them ended; on the destination, each from before it fetches until the source
//! settles it. Each is written before the step it names is taken, so a move cut short at any
//! point says how far it got.

use std::path::PathBuf;

use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{MoveId, Sent, WorktreeId};
use serde::{Deserialize, Serialize};

/// The file's whole content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovesFile {
    #[serde(default)]
    pub leaving: Vec<Leaving>,
    #[serde(default)]
    pub arriving: Vec<Arriving>,
}

/// A move of a worktree from this host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leaving {
    pub id: MoveId,
    pub to: DeviceId,
    /// The project's main checkout here.
    pub project: PathBuf,
    pub worktree: WorktreeId,
    /// The checkout's folder here.
    pub folder: PathBuf,
    pub branch: String,
    /// How many moves the worktree had made before this one.
    pub moves: u32,
    /// The step about to be taken, or taken.
    pub step: Leave,
    /// The snapshot sent, once it's taken: what the copy here is parked with.
    pub sent: Option<Sent>,
}

/// The steps of a move on its source that the store says it reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Leave {
    /// It waits until none of the worktree's chats is at work, and holds them.
    Wait,
    /// The worktree's terminals are stopped.
    Stop,
    /// Its work is snapshotted, here alone.
    Snapshot,
    /// The destination receives it: from here on, the destination has to be asked.
    Send,
    /// The worktree's chats are handed over to the destination's agent host.
    HandOver,
    /// The destination records it current.
    TurnOver,
    /// The destination answers whether it has it whole, and the copy here is parked if so.
    Settle,
}

/// A move of a worktree to this host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Arriving {
    pub id: MoveId,
    pub worktree: WorktreeId,
    /// The repository it arrives in, as the project's main checkout or the repository itself.
    pub project: PathBuf,
    /// Whether the repository was made for this move, or for another to here not settled when
    /// this one came: a project of the host's since, removed when what arrived in it is undone.
    pub made: bool,
    /// The checkout's folder here.
    pub folder: PathBuf,
    pub branch: String,
    pub sent: Sent,
    /// How many moves the worktree had made before this one.
    pub moves: u32,
    /// The hosts that hold a parked copy of it once it's current here.
    #[serde(default)]
    pub parked: Vec<DeviceId>,
    pub landing: Landing,
    /// The step about to be taken, or taken.
    pub step: Arrive,
}

/// The checkout a move arrives in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Landing {
    /// Made by the move: where its branch was before, if it was here.
    First { was: Option<String> },
    /// The copy the work left parked here on the branch `parked_on`, brought forward: where
    /// the branch it arrives on was before, if it was here.
    Parked {
        parked_on: String,
        was: Option<String>,
    },
}

/// The steps of a move on its destination that the store says it reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Arrive {
    /// The move's commits are fetched from the source.
    Fetch,
    /// The checkout is made, or the parked copy brought forward.
    Checkout,
    /// The ignored files that came along are written.
    Files,
    /// It's all here, kept from every listing until it turns over.
    Arrived,
}
