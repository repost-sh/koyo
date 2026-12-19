//! Who calls, as a client opens its session (`AppService.OpenSession`), and what the app says
//! it may do; and how terminals look in the theme, which a phone draws them in.

use koyo_term_api::Colors;
use serde::{Deserialize, Serialize};

use crate::Scope;

/// Who is calling, as the client says. Self-reported: it names the caller in prompts and
/// Settings, and guards against surprises, not impersonation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    /// The client's name: an MCP client's `clientInfo.name`, or `koyo app`.
    pub name: String,
    /// The client's version.
    pub version: String,
}

/// Who opens a session, all of it as the client says: Koyo checks that a chat or terminal it
/// names exists, not that the caller runs there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Introduction {
    /// Who is calling.
    pub client: ClientInfo,
    /// The Koyo terminal the caller runs in (`KOYO_TERMINAL`, a `term_…` handle).
    pub terminal: Option<String>,
    /// The Koyo chat whose agent calls (`KOYO_CHAT`, the chat's id): Koyo's MCP server in a
    /// chat's session.
    pub chat: Option<String>,
    /// The caller's worktree (`KOYO_WORKTREE`).
    pub worktree: Option<String>,
    /// The caller's working folder.
    pub cwd: Option<String>,
    /// The caller's process id.
    pub pid: u32,
}

impl Introduction {
    /// This process as `client`, saying nothing about where it runs.
    pub fn new(client: ClientInfo) -> Introduction {
        Introduction {
            client,
            terminal: None,
            chat: None,
            worktree: None,
            cwd: None,
            pid: std::process::id(),
        }
    }

    /// This process as `client`, with the terminal, chat and worktree its environment names
    /// (`KOYO_TERMINAL`, `KOYO_CHAT`, `KOYO_WORKTREE`) and its working folder.
    pub fn from_env(client: ClientInfo) -> Introduction {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        Introduction {
            terminal: var("KOYO_TERMINAL"),
            chat: var("KOYO_CHAT"),
            worktree: var("KOYO_WORKTREE"),
            cwd: std::env::current_dir()
                .ok()
                .map(|dir| dir.to_string_lossy().into_owned()),
            ..Introduction::new(client)
        }
    }
}

/// A session the app made: its id, which every other call names, and what the caller may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Welcome {
    pub session: String,
    pub grant: Vec<Scope>,
}

/// How terminals look in the theme, and the theme the rest is drawn from: the colours of the
/// Mac's theme for each appearance, as a terminal is drawn in them on every device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub dark: Colors,
    pub light: Colors,
}
