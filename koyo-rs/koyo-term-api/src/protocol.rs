//! What a client asks of the daemon and what it answers, as both sides' code says it; the wire's
//! form of each is the schema's, `proto/koyo/term/v1`, and `convert` turns one into the other.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

mod hello;
mod open;
mod read;

pub use hello::{ClientKind, DAEMON_VERSION, Hello, Welcome};
pub use open::{Account, IfExists, Naming, OpenRequest, Place, Program};
pub use read::{Diagnostics, LogFrom};

use crate::terminal::{Controller, Handle, Size, Status, WorktreeRef};

/// How a client attaches: able to write (and to size the terminal) or only to watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachMode {
    Control,
    Observe,
}

/// How a view attaches to a terminal: its size, whether it may type or only watch, where its
/// engine already is, and whether attaching claims the size and theme lead immediately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachOptions {
    pub size: Option<Size>,
    pub mode: AttachMode,
    pub since: Option<u64>,
    pub lead: bool,
}

impl AttachOptions {
    /// Attaches in control without claiming lead (unless no view has ever led the terminal).
    #[must_use]
    pub const fn control(size: Option<Size>, since: Option<u64>) -> Self {
        Self {
            size,
            mode: AttachMode::Control,
            since,
            lead: false,
        }
    }

    /// Attaches in control and claims the terminal's size and theme lead immediately, as a
    /// focused view does.
    #[must_use]
    pub const fn leading(size: Option<Size>, since: Option<u64>) -> Self {
        Self::control(size, since).with_lead(true)
    }

    /// Sets whether this control attach claims the terminal's size and theme lead immediately;
    /// observers never lead.
    #[must_use]
    pub const fn with_lead(mut self, lead: bool) -> Self {
        self.lead = lead && matches!(self.mode, AttachMode::Control);
        self
    }

    /// Attaches as an observer: never types and never sizes the terminal.
    #[must_use]
    pub const fn observe(since: Option<u64>) -> Self {
        Self {
            size: None,
            mode: AttachMode::Observe,
            since,
            lead: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Int,
    Term,
    Hup,
    Kill,
    Tstp,
    Cont,
}

impl Signal {
    /// Its number on the system this is built for, where the daemon sends it: systems number
    /// some apart, as Linux's `SIGTSTP` and `SIGCONT`, 20 and 18, are macOS's 18 and 19.
    pub fn number(self) -> i32 {
        match self {
            Signal::Int => libc::SIGINT,
            Signal::Term => libc::SIGTERM,
            Signal::Hup => libc::SIGHUP,
            Signal::Kill => libc::SIGKILL,
            Signal::Tstp => libc::SIGTSTP,
            Signal::Cont => libc::SIGCONT,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Signal::Int => "SIGINT",
            Signal::Term => "SIGTERM",
            Signal::Hup => "SIGHUP",
            Signal::Kill => "SIGKILL",
            Signal::Tstp => "SIGTSTP",
            Signal::Cont => "SIGCONT",
        }
    }
}

/// `Send`: what to write, in this order: Ctrl-C when `interrupt`, the text, the paste, the
/// keys, then Enter when `enter`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendRequest {
    pub handle: Handle,
    /// Typed as is, a newline sent as Enter.
    pub text: Option<String>,
    /// Bracketed when the program asked for bracketed paste.
    pub paste: Option<String>,
    /// Keys by name, with modifiers: `enter`, `ctrl+c`, `shift+tab`, `up`, `f5`.
    pub keys: Vec<String>,
    pub enter: bool,
    pub interrupt: bool,
}

/// The screen as `ReadScreen` answers it: a line a row, trailing blanks trimmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenRead {
    pub name: String,
    pub title: String,
    pub cols: u16,
    pub rows: u16,
    pub alt_screen: bool,
    pub mouse: bool,
    pub cursor: Option<ScreenCursor>,
    /// Counts the daemon's reads of this screen.
    pub frame: u64,
    pub status: Status,
    pub lines: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenCursor {
    pub row: u16,
    pub col: u16,
    pub visible: bool,
}

/// A program's output as text, as `ReadStream` answers it: `next` is where the following read
/// starts; `oldest` the oldest offset still held; `truncated` says output between `since` and
/// `oldest` is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamRead {
    pub text: String,
    pub next: u64,
    pub oldest: u64,
    pub truncated: bool,
}

/// A worktree as `ListWorktrees` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeSummary {
    pub worktree: WorktreeRef,
    pub terminals: u32,
    pub needs_input: u32,
}

/// Why a request failed, in the words the MCP tools use too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    WorktreeRequired,
    WorktreeNotFound,
    AmbiguousWorktree,
    TerminalNotFound,
    AmbiguousTerminal,
    NameTaken,
    PersonHasControl,
    ControlTakenBy,
    ControlRequired,
    Exited,
    Timeout,
    InvalidArgument,
    ScopeDenied,
    ConfirmationRequired,
    AppNotRunning,
    /// The daemon doesn't do this yet.
    Unsupported,
    /// Something broke in the daemon; the message says what.
    Internal,
}

/// What an error names, when a code alone doesn't tell the caller what to do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorDetails {
    /// Who holds control (`person_has_control`, `control_taken_by`, `control_required`).
    Holder { holder: Controller },
    /// The terminal that already has the name (`name_taken`).
    Existing { handle: Handle },
    /// The terminals a default could have meant (`ambiguous_terminal`).
    Terminals { handles: Vec<Handle> },
    /// The worktrees a selector matched (`ambiguous_worktree`).
    Worktrees { paths: Vec<PathBuf> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolError {
    pub code: ErrorCode,
    pub message: String,
    /// Whether the same call may succeed later without a change by the caller.
    pub retryable: bool,
    /// Boxed so a `Result` with this error stays small.
    pub details: Option<Box<ErrorDetails>>,
}

impl ProtocolError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> ProtocolError {
        ProtocolError {
            code,
            message: message.into(),
            retryable: false,
            details: None,
        }
    }

    #[must_use]
    pub fn retryable(mut self) -> ProtocolError {
        self.retryable = true;
        self
    }

    #[must_use]
    pub fn with_details(mut self, details: ErrorDetails) -> ProtocolError {
        self.details = Some(Box::new(details));
        self
    }
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for ProtocolError {}
