//! The chats a container's processes ask its door for pipes of (`crate::door`), and what Koyo's
//! app tells the host of the CLI chats its windows show (`OpenCliChat`, `CloseCliChat`), which
//! with the chats its windows have open says which window acts for each chat.

use serde::{Deserialize, Serialize};

use super::ids::{CliChatId, ThreadId};

/// The chat a pipe is for: one of Koyo's chat view, or one that runs in a provider's own CLI.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PipeParams {
    Chat(ThreadId),
    CliChat(CliChatId),
}

/// A CLI chat's pane came to show it: `resume` when it's shown again as the connection comes
/// back or the window is restored at launch, which is no act on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliOpenParams {
    pub chat: CliChatId,
    pub resume: bool,
}
