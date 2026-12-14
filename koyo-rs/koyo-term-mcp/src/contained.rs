//! `koyo mcp --in-container`: Koyo's MCP server for a chat that runs in a Cloud worktree's
//! container. The container has one way out to Koyo, its door: the agent host's socket for that
//! container, which a proxy device puts inside it. Both of the server's legs go through it, each
//! a pipe of the chat this process serves (`KOYO_CHAT`, or `KOYO_CLI_CHAT` for a chat in its
//! own CLI): `pipe.terminals` to the terminal daemon, which holds it to the container's
//! worktree, and `pipe.window` to the app of the window that acts for the chat, which serves it
//! as a chat. Outside a container nothing answers either on the door it's given.

use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use koyo_agent_wire::client::{ClientError, Piped, piped};
use koyo_agent_wire::protocol::methods::{ClientKind, HelloParams, Method, PipeTerminals, PipeWindow};
use koyo_agent_wire::protocol::pipes::PipeParams;
use koyo_agent_wire::protocol::wire::{ErrorCode as WireCode, WireError};
use koyo_app_api::{CallError, ControlError, ErrorCode};
use koyo_rpc::channel::Pipe;
use koyo_term_control::{CliChat, ProtocolError};
use serde::de::DeserializeOwned;

use crate::server::{AppSide, Lists};
use crate::socket::through_door;
use crate::Reach;

/// The variable that names the chat-view chat an agent works in, as its session is started.
pub const CHAT_ENV: &str = "KOYO_CHAT";

/// A container's door, and the chat whose pipes this process opens through it.
#[derive(Clone, Debug)]
pub struct Door {
    path: PathBuf,
    chat: PipeParams,
    release: &'static str,
}

impl Door {
    /// The door at `path`, for `chat`, as a process of Koyo's `release`.
    pub fn new(path: PathBuf, chat: PipeParams, release: &'static str) -> Door {
        Door {
            path,
            chat,
            release,
        }
    }

    /// The chat the environment names: a chat in its own CLI by `KOYO_CLI_CHAT`, else one of
    /// Koyo's chat view by `KOYO_CHAT`.
    pub fn chat_from_env() -> Option<PipeParams> {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        if let Some(id) = var(CliChat::ENV) {
            return Some(PipeParams::CliChat(koyo_agent_wire::protocol::ids::CliChatId(id)));
        }
        var(CHAT_ENV).map(|id| PipeParams::Chat(koyo_agent_wire::protocol::ids::ThreadId(id)))
    }

    /// How the server reaches the terminals and the app through this door: both as a chat on a
    /// server is served them, with nothing to launch.
    pub fn reaches(self) -> (Reach, AppSide) {
        let app = AppSide {
            connect: through_door(self.clone()),
            launcher: None,
            lists: Lists::OnAServer,
        };
        (Reach::Door(self), app)
    }

    /// A pipe to the terminal daemon, held to the container's worktree.
    pub(crate) fn terminals(&self) -> Result<Piped<UnixStream>, ProtocolError> {
        self.open::<PipeTerminals>(&self.chat).map_err(|error| {
            let internal = koyo_term_control::ErrorCode::Internal;
            let (code, message, retryable) = said(error, "Koyo's terminals", internal);
            let mut refused = ProtocolError::new(code, message);
            refused.retryable = retryable;
            refused
        })
    }

    /// A pipe to the app of the window that acts for the chat, which serves it as that chat.
    /// With no window acting, the host says the app isn't running.
    pub(crate) fn window(&self) -> Result<Pipe, CallError> {
        let piped = self.open::<PipeWindow>(&self.chat).map_err(window_refused)?;
        Ok(Pipe::from(piped.stream).with_read(piped.read))
    }

    /// Dials the door and asks it for the pipe `M` makes.
    fn open<M>(&self, params: &M::Params) -> Result<Piped<UnixStream>, ClientError>
    where
        M: Method<Result = koyo_agent_wire::protocol::methods::Empty>,
    {
        let stream = koyo_daemon::connect(&self.path)?;
        let hello = HelloParams::new(ClientKind::Cli, self.release);
        piped::<M, _>(stream, &hello, params)
    }
}

/// Why the door gave no pipe to the window, as a call of the app fails: the host's word that no
/// app serves one is the app not running; its other refusals keep their words and their retry,
/// as `not_found` when what they name isn't there, else `internal`; a host of another build says
/// which side is behind; anything else is the door that couldn't be got through, which another
/// try may get past.
fn window_refused(error: ClientError) -> CallError {
    let (code, message, retryable) = match error {
        ClientError::Host(WireError {
            code: WireCode::AppNotRunning,
            message,
            ..
        }) => return CallError::AppNotRunning { message },
        ClientError::Host(WireError {
            code: WireCode::NotFound,
            message,
            retryable,
        }) => (ErrorCode::NotFound, message, retryable),
        ClientError::Host(WireError {
            message, retryable, ..
        }) => (ErrorCode::Internal, message, retryable),
        ClientError::Mismatch(behind) => (
            ErrorCode::Internal,
            format!("Koyo's window can't be reached, as Koyo here and the server's differ: {behind}."),
            false,
        ),
        other => (
            ErrorCode::Internal,
            format!("Koyo's window can't be reached through this container's door: {other}"),
            true,
        ),
    };
    ControlError::new(code, message).retryable(retryable).into()
}

/// What a pipe's refusal says to the agent, as a code of the side it was for, its words and
/// whether asking again may go otherwise. The host's refusal keeps its code where that side has
/// one of the same name, else `internal`, with its words and its retry; a host of another build
/// says which side is behind; anything else is the door that couldn't be got through, which
/// another try may get past, as when the agent host restarts.
fn said<C: DeserializeOwned>(error: ClientError, side: &str, internal: C) -> (C, String, bool) {
    match error {
        ClientError::Host(WireError {
            code,
            message,
            retryable,
        }) => {
            let code = (serde_json::to_value(code).ok())
                .and_then(|name| serde_json::from_value(name).ok())
                .unwrap_or(internal);
            (code, message, retryable)
        }
        ClientError::Mismatch(behind) => {
            let code = serde_json::from_value(serde_json::json!("daemon_version_mismatch"))
                .unwrap_or(internal);
            let message = format!("{side} can't be reached, as Koyo here and the server's differ: {behind}.");
            (code, message, false)
        }
        other => (
            internal,
            format!("{side} can't be reached through this container's door: {other}"),
            true,
        ),
    }
}
