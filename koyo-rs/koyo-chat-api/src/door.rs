//! A container's door: the agent host's socket for one container, which the container's proxy
//! device puts in it as its `<data>/agents/host.sock`, speaking one JSON object a line, as
//! `koyo-js/koyo-agent-host/src/protocol/wire.ts` has it. A container's processes say hello on it
//! and ask it for pipes for their chat (`piped`): to the terminal daemon, held to the container's
//! worktree, and to a window of an app's, which no Mac serves through a door. The gateway keeps the
//! doors from part D on, speaking `koyo.chat.v1`, and this goes.

mod piped;

use serde::{Deserialize, Serialize};

pub use piped::{DoorError, Piped, piped};

use crate::pipes::PipeParams;

/// The protocol a door speaks (`docs/remote.md` 5.5): a client and a door work together when
/// theirs match. The host's (`koyo-js/koyo-agent-host/src/protocol/wire.ts`) is the same number.
pub const PROTOCOL: u32 = 6;

/// The longest line either side accepts.
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

/// The pipes a door opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pipe {
    /// To the terminal daemon, held by the daemon to the container's worktree: after the answer,
    /// the bytes either way are the daemon's own protocol.
    Terminals,
    /// To the app of the window that acts for the chat; refused, `app_not_running`, as no Mac can
    /// act for a chat through a door.
    Window,
}

impl Pipe {
    /// The method that asks for it.
    fn method(self) -> &'static str {
        match self {
            Pipe::Terminals => "pipe.terminals",
            Pipe::Window => "pipe.window",
        }
    }
}

/// Why a door refused a request, in its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    UnknownMethod,
    /// A method before `hello`, or another container's chat.
    NotAllowed,
    ThreadNotFound,
    RunNotFound,
    RequestNotFound,
    Conflict,
    ProviderUnavailable,
    Internal,
    NotFound,
    /// No app can act for the chat.
    AppNotRunning,
    /// A code this build doesn't know, from a newer host.
    #[serde(untagged)]
    Unknown(String),
}

/// A door's refusal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireError {
    pub code: ErrorCode,
    pub message: String,
    /// Whether asking again may go otherwise; left out when it may not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retryable: bool,
}

/// Who says hello to a door: one of the container's processes, of Koyo's `release`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Hello<'a> {
    client: Client,
    protocol: u32,
    release: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Client {
    kind: &'static str,
}

/// What a door answers a hello: its protocol and the release it came with.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct Met {
    protocol: u32,
    release: String,
}

/// The line asking request `id` of `method` with `params`, its newline included.
fn line<P: Serialize>(id: u64, method: &str, params: &P) -> serde_json::Result<String> {
    #[derive(Serialize)]
    struct Request<'a, P> {
        id: u64,
        method: &'a str,
        params: &'a P,
    }
    let mut line = serde_json::to_string(&Request { id, method, params })?;
    line.push('\n');
    Ok(line)
}

/// What a door asks for a pipe of `chat` as.
fn pipe_line(pipe: Pipe, chat: &PipeParams) -> serde_json::Result<String> {
    line(2, pipe.method(), chat)
}
