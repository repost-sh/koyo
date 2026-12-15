//! `koyo mcp --in-container`: Koyo's MCP server for a chat that runs in a Cloud worktree's
//! container. The container has one way out to Koyo, its door: `<data>/gateway/door.sock` in it,
//! which its proxy device connects to the door the server's gateway keeps for the container
//! (`koyo_daemon::gateway::door`). Both of the server's legs dial it and speak gRPC through it:
//! the terminals' calls, which the gateway passes on to the terminal daemon as the container's,
//! held to its worktree; and the app's, each naming the chat this process serves (`KOYO_CHAT`, or
//! `KOYO_CLI_CHAT` for a chat in its own CLI), which the gateway passes on to the app of the
//! window that acts for the chat, or answers that none does. Outside a container nothing answers
//! on the door it's given.

use std::path::PathBuf;

use koyo_app_api::rpc::Client;
use koyo_app_api::{CallError, ControlError, Introduction};
use koyo_rpc::DoorChat;
use koyo_rpc::channel::Pipe;
use koyo_term_control::{CliChat, ErrorCode, ProtocolError};

use crate::Reach;
use crate::server::{AppSide, Lists};
use crate::socket::through_door;

/// The variable that names the chat-view chat an agent works in, as its session is started.
pub const CHAT_ENV: &str = "KOYO_CHAT";

/// A container's door, and the chat whose calls this process makes through it.
#[derive(Clone, Debug)]
pub struct Door {
    path: PathBuf,
    chat: DoorChat,
}

impl Door {
    /// The door at `path`, for `chat`.
    pub fn new(path: PathBuf, chat: DoorChat) -> Door {
        Door { path, chat }
    }

    /// The chat the environment names: a chat in its own CLI by `KOYO_CLI_CHAT`, else one of
    /// Koyo's chat view by `KOYO_CHAT`.
    pub fn chat_from_env() -> Option<DoorChat> {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        if let Some(id) = var(CliChat::ENV) {
            return Some(DoorChat::Cli(id));
        }
        var(CHAT_ENV).map(DoorChat::Chat)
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

    /// A connection through the door for the terminal daemon's calls, which the gateway holds to
    /// the container's worktree.
    pub(crate) fn terminals(&self) -> Result<Pipe, ProtocolError> {
        self.dial().map_err(|error| {
            let words =
                format!("Koyo's terminals can't be reached through this container's door: {error}");
            ProtocolError::new(ErrorCode::Internal, words).retryable()
        })
    }

    /// A client of the app of the window that acts for the chat, through the door, its session
    /// opened as `introduction` says and every call naming the chat. With no window acting, the
    /// gateway says the app isn't there.
    pub(crate) fn app(&self, introduction: Introduction) -> Result<Client, CallError> {
        let pipe = self.dial().map_err(|error| {
            let words =
                format!("Koyo's window can't be reached through this container's door: {error}");
            CallError::from(ControlError::internal(words).retryable(true))
        })?;
        Client::open_as_chat(pipe, introduction, &self.chat)
    }

    /// A new connection to the door.
    fn dial(&self) -> std::io::Result<Pipe> {
        koyo_daemon::connect(&self.path).map(Pipe::from)
    }
}
