//! A thread as lists show it (`docs/chat.md` 4.4), as `ThreadSummary` in
//! `koyo-js/koyo-agent-host/src/protocol/model.ts` has it, with what it's doing.

use serde::{Deserialize, Serialize};

use super::ids::{ThreadId, Time};
use super::model::{Effort, Mode};
use super::requests::RequestKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Idle,
    Working,
    Failed,
}

/// What an agent runs beside its turn (`docs/activity.md`): its subagents at work, their own among
/// them, and the tasks it has in the background, as a shell or a Monitor, which it goes on from as
/// they end. The chat isn't done while there's any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beside {
    pub subagents: u64,
    pub tasks: u64,
}

/// A thread as lists show it, with what it needs derived (`docs/chat.md` 4.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a list's row as the host sends it, and each of these is its own setting or state"
)]
pub struct ThreadSummary {
    pub id: ThreadId,
    pub cwd: String,
    pub title: String,
    pub provider: String,
    pub model: Option<String>,
    /// What the chat chose of the rest of what it runs with, as [`Thread`](super::model::Thread)
    /// has it.
    #[serde(default)]
    pub effort: Option<Effort>,
    #[serde(default)]
    pub fast: bool,
    #[serde(default)]
    pub permission: Option<Mode>,
    #[serde(default)]
    pub plan: bool,
    pub status: Status,
    /// What the oldest pending request asks of the person.
    pub needs: Option<RequestKind>,
    /// What the agent runs beside its turn: nothing while no session runs.
    pub beside: Beside,
    pub queued: u64,
    pub unread: bool,
    pub tab_open: bool,
    pub updated_at: Time,
    /// The start of what was said last in it, the person's message or the agent's reply, on one
    /// line, as a tab's row shows it; none before anything was, or from an older host.
    #[serde(default)]
    pub said: Option<String>,
}
