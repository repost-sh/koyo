//! Who calls: the client a session names, and where it runs, as it says; for a Cloud chat on a
//! server, as that server's gateway named it, passing the chat's call on from its container's
//! door; or, for the person on a device of the pool, the device the gateway named on the
//! forwarded socket.

use std::path::PathBuf;

use koyo_app_api::ops::activity::Caller as Logged;
use koyo_app_api::{ClientInfo, Introduction};
use koyo_rpc::DoorChat;

use crate::place::HostId;

/// The kinds of agent Koyo runs, as `Caller::key` names them: `chat:<id>`, `terminal:<handle>`;
/// and the person on a device of the pool, `device:<key>`.
const CHAT: &str = "chat";
const TERMINAL: &str = "terminal";
const DEVICE: &str = "device";

/// A client that opened a session, as it said it: self-reported, so it names the caller in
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
    /// The session it calls in, numbered as it said hello: what the person's consent for one of
    /// their pages is bound to, since anything can open a session under another's name.
    pub session: u64,
    /// The host it runs on, whose chat, terminal and folders it names: this Mac, but for a Cloud
    /// chat on a server, which calls through its container's door.
    pub host: HostId,
    /// The device of the pool the person calls from, by its key in hex, as the gateway that
    /// proved the key named it: none for a caller on this Mac or a Cloud chat.
    pub device: Option<String>,
}

/// How a session's caller reached the app, which says who it is; each call in the session comes
/// the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    /// On the app's socket: who it says it is.
    Here,
    /// On the forwarded socket: the person on the device of the pool the gateway named, by its
    /// key in hex.
    Device(String),
    /// On the forwarded socket, naming a chat: the agent of the Cloud chat `chat` on the server
    /// the gateway named, by its key in hex, whose container's door passed the call on.
    Chat { host: String, chat: DoorChat },
}

impl Caller {
    /// The caller an introduction describes, in session `session`.
    pub fn from_introduction(hello: &Introduction, session: u64) -> Caller {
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
            session,
            host: HostId::This,
            device: None,
        }
    }

    /// The person on the device `key` of the pool, in session `session`, by the client
    /// `hello` names: what it says of where it runs isn't read, as a device runs nowhere here.
    pub fn device(hello: &Introduction, key: String, session: u64) -> Caller {
        Caller {
            client: hello.client.clone(),
            terminal: None,
            chat: None,
            in_cli_chat: false,
            worktree: None,
            cwd: None,
            session,
            host: HostId::This,
            device: Some(key),
        }
    }

    /// The agent of a Cloud chat on the server `host`, in session `session`, by the client `hello`
    /// names: what it says of where it runs isn't read, as the window knows its chat and its
    /// worktree.
    pub fn in_cloud(hello: &Introduction, host: HostId, session: u64) -> Caller {
        Caller {
            client: hello.client.clone(),
            terminal: None,
            chat: None,
            in_cli_chat: false,
            worktree: None,
            cwd: None,
            session,
            host,
            device: None,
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

    /// Whether an external client's `name` would pass for an agent Koyo runs or a device of the
    /// pool, as `key` names them.
    pub fn agent_name(name: &str) -> bool {
        [CHAT, TERMINAL, DEVICE].into_iter().any(|kind| {
            name.strip_prefix(kind)
                .is_some_and(|rest| rest.starts_with(':'))
        })
    }

    /// Who the activity log says made a call: the person on a device, a chat's agent, an agent
    /// in a terminal, or a client by its name.
    pub fn logged(&self) -> Logged {
        if let Some(key) = &self.device {
            return Logged::Device(key.clone());
        }
        match (self.chat.as_deref(), self.terminal.as_deref()) {
            (Some(id), _) => Logged::Chat(id.to_owned()),
            (None, Some(handle)) => Logged::Terminal(handle.to_owned()),
            (None, None) => Logged::Client(self.client.name.clone()),
        }
    }

    /// What receipts and prompts know the caller by: who the activity log says it is, as text.
    pub fn key(&self) -> String {
        self.logged().into()
    }

    /// Whether it calls from outside Koyo's terminals and chats and isn't the person on a
    /// device, so the policy decides for it.
    pub fn external(&self) -> bool {
        self.agent().is_none() && self.device.is_none()
    }

    /// Whether the window asks the person before a destructive call of its is carried out: for
    /// every caller but the person on a device, which asked them itself.
    pub fn confirms_in_window(&self) -> bool {
        self.device.is_none()
    }

    /// How the person's prompts name it.
    pub fn label(&self) -> String {
        let name = &self.client.name;
        if let Some(key) = &self.device {
            return format!("{name} (on {DEVICE} {key})");
        }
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
