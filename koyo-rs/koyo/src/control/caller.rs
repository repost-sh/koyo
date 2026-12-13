//! Who calls: the client a hello names, and where it runs, as it says; and what of the window
//! it sees, which nothing it says sets: the whole window for a caller of this Mac, its seat for a
//! chat on another host, whose pipe the app served (`control/pipe.rs`).

use std::fmt;
use std::path::PathBuf;

use koyo_agent::protocol::pipes::PipeParams;
use koyo_app_control::{ClientInfo, Hello, Reach};

use crate::place::{HostId, Seat};

/// The kinds of agent Koyo runs, as `CallerKey` says them: `chat:<id>`, `terminal:<handle>`,
/// and a held chat's `held:<host>:<folder>:<chat>`.
const CHAT: &str = "chat";
const TERMINAL: &str = "terminal";
const HELD: &str = "held";

/// What of the window a caller sees.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Sight {
    /// All of it, as every caller of this Mac does.
    Whole,
    /// Its seat alone: a chat on another host, held to its worktree there.
    Seat(Held),
}

/// A chat on another host whose window pipe the app served: its seat, the host the pipe came
/// from and the worktree folder that host named, and its chat there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Held {
    pub seat: Seat,
    pub chat: PipeParams,
}

impl Sight {
    /// Why a call that reaches `reach` isn't served to a caller of this sight, in that reach's
    /// words: every reach is served to a caller of this Mac; the window's alone to a seat, as a
    /// server has none of this Mac's browser, files, person's own or apps.
    pub fn refuses(&self, reach: Reach) -> Option<&'static str> {
        match (self, reach) {
            (Sight::Whole, _) | (Sight::Seat(_), Reach::Window) => None,
            (Sight::Seat(_), Reach::Browser) => Some("A chat on a server opens no web pages yet."),
            (Sight::Seat(_), Reach::Person) => {
                Some("That's the person's own, which a chat on a server can't reach.")
            }
            (Sight::Seat(_), Reach::Disk) => {
                Some("That needs this Mac's files, which a chat on a server can't reach.")
            }
            (Sight::Seat(_), Reach::Mac) => Some(
                "That needs this Mac: a chat on a server can't use its simulators or agent desktop, or bring Koyo forward.",
            ),
        }
    }

    /// Whether a call that reaches `reach` is served to a caller of this sight.
    pub fn serves(&self, reach: Reach) -> bool {
        self.refuses(reach).is_none()
    }

    /// The seat, for a held caller.
    pub fn held(&self) -> Option<&Held> {
        match self {
            Sight::Whole => None,
            Sight::Seat(held) => Some(held),
        }
    }
}

impl fmt::Display for Held {
    /// As its key says it: `held:<host>:<folder>:chat:<id>`, or `:cli:<id>` for a CLI chat.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let host = match self.seat.host {
            HostId::This => String::new(),
            HostId::Member(member) => member.to_string(),
        };
        let folder = self.seat.path.display();
        match &self.chat {
            PipeParams::Chat(id) => write!(f, "{HELD}:{host}:{folder}:{CHAT}:{}", id.0),
            PipeParams::CliChat(id) => write!(f, "{HELD}:{host}:{folder}:cli:{}", id.0),
        }
    }
}

/// Who a caller is to what Koyo keeps for it: its receipts, the confirmation it waits on, the
/// person's consents and the page and device it acted on last, and the activity log. A
/// client's name never equals a chat's or a terminal's key, whatever it says.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CallerKey {
    /// A Koyo chat's agent, by the chat's id.
    Chat(String),
    /// An agent in a Koyo terminal, by the terminal's handle.
    Terminal(String),
    /// A chat on another host, held to its seat, by its seat and its chat there.
    Held(Held),
    /// Any other client, by the name it said hello with.
    Client(String),
}

impl fmt::Display for CallerKey {
    /// As the activity log and a lease's holder say it: `chat:<id>`, `terminal:<handle>`, or
    /// the client's name.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallerKey::Chat(id) => write!(f, "{CHAT}:{id}"),
            CallerKey::Terminal(handle) => write!(f, "{TERMINAL}:{handle}"),
            CallerKey::Held(held) => held.fmt(f),
            CallerKey::Client(name) => f.write_str(name),
        }
    }
}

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
    /// What of the window it sees: the whole of it, but for a pipe's caller.
    pub sight: Sight,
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
            sight: Sight::Whole,
        }
    }

    /// The caller of a window pipe the app served for `held`, its hello naming it alone: what
    /// it says of where it runs isn't read, as its seat is the pipe's.
    pub fn held(hello: &Hello, held: Held) -> Caller {
        Caller {
            client: hello.client.clone(),
            terminal: None,
            chat: None,
            in_cli_chat: false,
            worktree: None,
            cwd: None,
            connection: None,
            sight: Sight::Seat(held),
        }
    }

    /// Where in Koyo it runs, for an agent Koyo runs: `(CHAT, id)`, else `(TERMINAL, handle)`.
    fn agent(&self) -> Option<(&'static str, &str)> {
        let held = self.sight.held().map(|held| match &held.chat {
            PipeParams::Chat(id) => (CHAT, id.0.as_str()),
            PipeParams::CliChat(id) => (CHAT, id.0.as_str()),
        });
        (held.or_else(|| self.chat.as_deref().map(|id| (CHAT, id))))
            .or_else(|| self.terminal.as_deref().map(|handle| (TERMINAL, handle)))
    }

    /// Whether it's a chat's agent, of a chat the agent host runs or of one in its provider's
    /// own CLI, which Settings → Chat → Koyo tools speaks for.
    pub fn of_a_chat(&self) -> bool {
        self.chat.is_some() || self.in_cli_chat || self.sight.held().is_some()
    }

    /// Whether an external client's `name` would read as an agent Koyo runs, as the person's
    /// prompts and the activity log say them.
    pub fn agent_name(name: &str) -> bool {
        [CHAT, TERMINAL, HELD].into_iter().any(|kind| {
            name.strip_prefix(kind)
                .is_some_and(|rest| rest.starts_with(':'))
        })
    }

    /// What Koyo keeps the caller's receipts, consents and log under: its chat for a chat's
    /// agent, its terminal for an agent in a terminal, else its client's name.
    pub fn key(&self) -> CallerKey {
        if let Some(held) = self.sight.held() {
            return CallerKey::Held(held.clone());
        }
        match (&self.chat, &self.terminal) {
            (Some(id), _) => CallerKey::Chat(id.clone()),
            (None, Some(handle)) => CallerKey::Terminal(handle.clone()),
            (None, None) => CallerKey::Client(self.client.name.clone()),
        }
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
            id: self.key().to_string(),
            label: self.label(),
        }
    }
}
