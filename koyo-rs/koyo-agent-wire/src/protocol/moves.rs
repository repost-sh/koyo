//! A worktree's chats on the move (`docs/hosts.md` 4.3): what a workspace service asks of the
//! agent hosts as it moves a worktree, as `koyo-js/koyo-agent-host/src/protocol/moves.ts` and
//! `arrival.ts` have it. The source's host holds the worktree's chats and hands them over in
//! pieces, the destination's takes each in as it comes, and the source's then forgets them.

use serde::{Deserialize, Serialize};

use super::attachments::as_base64;
use super::ids::{CliChatId, ThreadId};
use super::model::{Item, Run, Thread};
use super::requests::Request;

/// Where a worktree is: the host, its system, and the checkout's folder there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// The host's name, as the person knows it.
    pub host: String,
    /// The host's system, as `macOS` or `Linux`.
    pub system: String,
    pub folder: String,
}

/// A worktree's move, as the chats that came with it tell their agents (`docs/hosts.md` 5.1):
/// where it was and is, and the files git ignores that came with it, by their paths from the
/// checkout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrival {
    pub from: Place,
    pub to: Place,
    pub files: Vec<String>,
}

/// A worktree's chats, by the checkout's folder, as threads name their `cwd`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub cwd: String,
}

/// A worktree's chats, and the move that holds them, or asks to, by the id its workspace service
/// gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holding {
    pub cwd: String,
    pub r#move: String,
}

/// A move, by the id its workspace service gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfMove {
    pub r#move: String,
}

/// Whether a hold was taken: `false` when a release ended its wait first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub held: bool,
}

/// The next piece of a hand-over; `None` after the last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandedOver {
    pub piece: Option<Handed>,
}

/// A piece another host handed over, for the worktree arriving in `arrival.to.folder`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TakeInParams {
    pub arrival: Arrival,
    pub piece: Handed,
}

/// A piece of a worktree's chats, in the order the taking host writes them as they come: each
/// thread, then its rows, as the store has them; each chat that runs in a provider's own CLI;
/// each file the chats' messages attach; each file of a provider's conversation. A file's bytes,
/// and a thread's rows as stored, go in pieces of `ATTACHMENT_PIECE_BYTES` at most.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Handed {
    /// A thread as stored, with its latest change number, which a client resyncs from.
    Thread { thread: Box<Thread>, head: u64 },
    Rows {
        thread_id: ThreadId,
        runs: Vec<Run>,
        items: Vec<Item>,
        requests: Vec<Request>,
    },
    /// A chat in a provider's own CLI, and the conversation its CLI last said it's in.
    Cli {
        chat: CliChatId,
        provider: String,
        conversation: Option<String>,
    },
    /// The bytes of a file in the attachments folder from `offset`.
    Attachment {
        file: String,
        offset: u64,
        #[serde(with = "as_base64")]
        data: Vec<u8>,
    },
    /// The bytes from `offset` of a file of conversation `id` of `provider`, by its path from
    /// the folder the provider keeps the worktree's conversations in.
    Conversation {
        provider: String,
        id: String,
        path: String,
        offset: u64,
        #[serde(with = "as_base64")]
        data: Vec<u8>,
    },
}

/// The chats a hold waits for, in the order of their ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub cwd: String,
    pub threads: Vec<ThreadId>,
}

/// A worktree's chats, not subagents, in the order of their ids: what a move of it takes, and
/// waits for while any is at work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chats {
    pub chats: Vec<Chat>,
}

/// A chat of a worktree, and whether it's at work: a turn running, a subagent or a task beside
/// it, or a question waiting on its person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub thread_id: ThreadId,
    pub at_work: bool,
}

/// Whether a move holds the chats of a worktree, by the checkout's folder: no turn of them
/// starts while it does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderHeld {
    pub cwd: String,
    pub held: bool,
}
