//! What a session with the host hears without asking (`crate::session`): the changes to the chats
//! as lists show them, which `FollowThreads` tells, and the changes to each chat open, which its
//! `OpenThread` tells, each told as it comes.

use serde::{Deserialize, Serialize};

use crate::cli::CliChatSummary;
use crate::ids::{ItemId, ThreadId};
use crate::limits::AccountLimits;
use crate::model::{Beside, Item, NoticeLevel, Run, Thread, ThreadSummary};
use crate::moves::FolderHeld;
use crate::requests::Request;

/// A change the host tells.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A chat as lists show it, as what they show changed.
    ThreadSummary(ThreadSummary),
    /// A chat deleted.
    ThreadRemoved(Removed),
    /// The rows one step of an open chat's agent changed, whole.
    ThreadChanged(Box<Changed>),
    /// What an open chat's agent runs beside its turn, as that changes.
    ThreadBeside(RunsBeside),
    /// Text a streaming row of an open chat grew by, in order after the change that made the row.
    ItemAppended(Appended),
    /// Something the host says.
    HostNotice(HostNotice),
    /// How the providers stand may be other than the host last said: what its processes are given
    /// of the pool's account in use became another, so Claude Code runs as another account from
    /// now on, or as none.
    ProvidersChanged,
    /// What a chat's response said of the account's limits.
    AccountLimits(AccountLimits),
    /// A chat that runs in a provider's own CLI as lists show it: each one the host has heard
    /// from as the chats are followed, then each as what it shows changes.
    CliSummary(CliChatSummary),
    /// Whether a move holds the chats of a worktree: each folder held as the chats are followed,
    /// then each as that changes. No turn of a held chat starts, and no chat is made there.
    FolderHeld(FolderHeld),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub thread_id: ThreadId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    pub thread_id: ThreadId,
    /// The thread's sequence after the step, which a reopen passes as its `since_seq`.
    pub seq: u64,
    /// The thread itself, only when the step changed it.
    pub thread: Option<Thread>,
    pub runs: Vec<Run>,
    pub items: Vec<Item>,
    pub requests: Vec<Request>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunsBeside {
    pub thread_id: ThreadId,
    pub beside: Beside,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Appended {
    pub thread_id: ThreadId,
    pub item_id: ItemId,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostNotice {
    pub level: NoticeLevel,
    pub message: String,
}
