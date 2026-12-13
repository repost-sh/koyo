//! Who calls: the client a hello names, and where it runs, as it says; or, for a chat on
//! another host whose window pipe the app served, as that host said when it asked for the pipe.

use std::path::PathBuf;

use koyo_agent::protocol::pipes::PipeParams;
use koyo_app_control::{ClientInfo, Hello};

use crate::place::{HostId, Seat};

/// The kinds of agent Koyo runs, as `Caller::key` names them: `chat:<id>`, `terminal:<handle>`.
const CHAT: &str = "chat";
const TERMINAL: &str = "terminal";

/// A client that said hello, as it said it: self-reported, so it names the caller in
/// prompts and the activity log, and picks its defaults, but proves nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Caller {
    pub client: ClientInfo,
    /// The Koyo terminal it runs in, a `term_…` handle, for an agent in a terminal.
    pub terminal: Option<String>,
    /// The Koyo chat whose agent it is, the chat's id, for Koyo's MCP server in a chat.
    pub chat: Option<String>,
    /// Whether its terminal draws a chat's CLI, as the daemon said when it was welcomed: it's
    /// then that chat's agent, in the provider's own CLI.
    pub in_cli_chat: bool,
    /// The worktree its environment names (`KOYO_WORKTREE`).
    pub worktree: Option<PathBuf>,
    /// Its working folder.
    pub cwd: Option<PathBuf>,
    /// The connection it calls on, once welcomed: what the person's consent for one of their
    /// pages is bound to, since anything can say hello under another's name.
    pub connection: Option<u64>,
    /// The host it runs on, whose chat, terminal and folders it names: this Mac, but for a chat
    /// on another host, which calls on a window pipe.
    pub host: HostId,
}

/// A window pipe the app served: the worktree the chat's host named, and the chat.
#[derive(Clone, Debug)]
pub(crate) struct Piped {
    pub seat: Seat,
    pub chat: PipeParams,
}

impl Caller {
    /// The caller a hello describes.
    pub fn from_hello(hello: &Hello) -> Caller {
        let path = |value: &Option<String>| {
            (value.as_deref())
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        Caller {
            client: hello.client.clone(),
            terminal: hello.terminal.clone().filter(|handle| !handle.is_empty()),
            chat: hello.chat.clone().filter(|id| !id.is_empty()),
            in_cli_chat: false,
            worktree: path(&hello.worktree),
            cwd: path(&hello.cwd),
            connection: None,
            host: HostId::This,
        }
    }

    /// The caller of a window pipe the app served for `piped`, a chat-view chat on its host,
    /// in the worktree its host named: what its hello says of where it runs isn't read.
    pub fn piped(hello: &Hello, piped: &Piped) -> Caller {
        let chat = match &piped.chat {
            PipeParams::Chat(id) => Some(id.0.clone()),
            PipeParams::CliChat(_) => None,
        };
        Caller {
            client: hello.client.clone(),
            terminal: None,
            chat,
            in_cli_chat: false,
            worktree: Some(piped.seat.path.clone()),
            cwd: None,
            connection: None,
            host: piped.seat.host,
        }
    }

    /// Where in Koyo it runs, for an agent Koyo runs: `(CHAT, id)`, else `(TERMINAL, handle)`.
    fn agent(&self) -> Option<(&'static str, &str)> {
        (self.chat.as_deref().map(|id| (CHAT, id)))
            .or_else(|| self.terminal.as_deref().map(|handle| (TERMINAL, handle)))
    }

    /// Whether it's a chat's agent, of a chat the agent host runs or of one in its provider's
    /// own CLI, which Settings → Chat → Koyo tools speaks for.
    pub fn of_a_chat(&self) -> bool {
        self.chat.is_some() || self.in_cli_chat
    }

    /// Whether an external client's `name` would pass for an agent Koyo runs, as `key` names
    /// them.
    pub fn agent_name(name: &str) -> bool {
        [CHAT, TERMINAL].into_iter().any(|kind| {
            name.strip_prefix(kind)
                .is_some_and(|rest| rest.starts_with(':'))
        })
    }

    /// What receipts, prompts and the activity log know the caller by: `chat:<id>` for a
    /// chat's agent, `terminal:<handle>` for an agent in a terminal, else the client's name.
    pub fn key(&self) -> String {
        self.agent().map_or_else(
            || self.client.name.clone(),
            |(kind, id)| format!("{kind}:{id}"),
        )
    }

    /// Whether it calls from outside Koyo's terminals and chats, so the policy decides for it.
    pub fn external(&self) -> bool {
        self.agent().is_none()
    }

    /// How the person's prompts name it.
    pub fn label(&self) -> String {
        let name = &self.client.name;
        self.agent().map_or_else(
            || name.clone(),
            |(kind, id)| format!("{name} (in {kind} {id})"),
        )
    }

    /// The agent it is, as the lease of a page or of the agent desktop knows it.
    pub fn actor(&self) -> crate::browser::control::Actor {
        crate::browser::control::Actor {
            id: self.key(),
            label: self.label(),
        }
    }
}
