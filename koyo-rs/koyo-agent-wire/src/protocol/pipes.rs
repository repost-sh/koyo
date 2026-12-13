//! The pipes a container's processes open through its socket on the host, as
//! `koyo-js/koyo-agent-host/src/protocol/pipes.ts` has them: each for one of that container's
//! chats, which the host holds the pipe to. A window pipe joins its container's process to the
//! window that acts for the chat: the host asks that window's app for it (`pipe.wanted`), and the
//! app dials back and serves it (`pipe.serve`), or refuses it (`pipe.refuse`). Which window acts
//! is the one the chat was last worked from, among the apps that show it (`cli.open` says a CLI
//! chat's pane shows it, `cli.close` that none does).

use serde::{Deserialize, Serialize};

use super::ids::{CliChatId, ThreadId};
use super::wire::WireError;

/// The chat a pipe is for: one of Koyo's chat view, or one that runs in a provider's own CLI.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PipeParams {
    Chat(ThreadId),
    CliChat(CliChatId),
}

/// What a container's process asks a window pipe with: its chat, and what its build serves of
/// app control, its catalog's digest (`koyo_app_control::catalog_digest`) and its release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowParams {
    #[serde(flatten)]
    pub chat: PipeParams,
    pub catalog: String,
    pub release: String,
}

/// A window pipe, by the id the host gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipeId {
    pub pipe: String,
}

/// The window pipe `pipe` refused, and why: the container's process is told `error`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefuseParams {
    pub pipe: String,
    pub error: WireError,
}

/// A CLI chat's pane came to show it: `resume` when it's shown again as the connection comes
/// back or the window is restored at launch, which is no act on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliOpenParams {
    pub chat: CliChatId,
    pub resume: bool,
}

/// What the host asks of the window that acts for a chat: to dial back and serve the window pipe
/// `pipe` of the chat's container, whose worktree is `worktree`, for a process whose build serves
/// the catalog of digest `catalog`, of release `release`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    pub pipe: String,
    #[serde(flatten)]
    pub chat: PipeParams,
    pub worktree: String,
    pub catalog: String,
    pub release: String,
}
