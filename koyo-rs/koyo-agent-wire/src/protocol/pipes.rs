//! The pipes a container's processes open through its socket on the host, as
//! `koyo-js/koyo-agent-host/src/protocol/pipes.ts` has them: each for one of that container's
//! chats, which the host holds the pipe to.

use serde::{Deserialize, Serialize};

use super::ids::{CliChatId, ThreadId};

/// The chat a pipe is for: one of Koyo's chat view, or one that runs in a provider's own CLI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PipeParams {
    Chat(ThreadId),
    CliChat(CliChatId),
}
