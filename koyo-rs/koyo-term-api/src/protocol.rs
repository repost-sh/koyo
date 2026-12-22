//! What a client asks of the daemon and what it answers, as both sides' code says it; the wire's
//! form of each is the schema's, `proto/koyo/term/v1`, and `convert` turns one into the other.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod hello;
mod open;
mod read;
mod wait;

pub use hello::{ClientKind, DAEMON_VERSION, Hello, OLDEST_DAEMON, Welcome};
pub use open::{Account, OpenRequest, Place, Program};
pub use read::LogFrom;
pub use wait::{ScreenMatch, WaitRequest, Waited};

use crate::terminal::{Controller, Exit, Size, Status, TerminalSummary};
use crate::ulid::Handle;

/// How a view attaches to a terminal, in control as every view is, typing and sizing it as who
/// it's of may: its size, where its engine already is, and whether attaching claims the size and
/// theme lead immediately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachOptions {
    pub size: Option<Size>,
    pub since: Option<u64>,
    pub lead: bool,
}

impl AttachOptions {
    /// Attaches without claiming lead (unless no view has ever led the terminal).
    #[must_use]
    pub const fn new(size: Option<Size>, since: Option<u64>) -> Self {
        Self {
            size,
            since,
            lead: false,
        }
    }

    /// Sets whether attaching claims the terminal's size and theme lead immediately.
    #[must_use]
    pub const fn with_lead(mut self, lead: bool) -> Self {
        self.lead = lead;
        self
    }
}

/// `Send`: what to write, in this order: the text, the paste, the keys, then Enter when `enter`.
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
}

/// The screen as `ReadScreen` answers it: a line a row, trailing blanks trimmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenRead {
    /// What the terminal is called (`TerminalRecord::display_title`).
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
    /// How the terminal's program ended, once it has.
    pub exit: Option<Exit>,
    /// When the terminal was closed, in milliseconds since the epoch, for one closed a moment
    /// ago whose last screen this is.
    pub closed_ms: Option<u64>,
}

/// One terminal as `GetTerminal` answers it: as a list shows it, and when it was closed, for
/// one closed a moment ago that no list shows.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundTerminal {
    pub summary: TerminalSummary,
    /// When it was closed, in milliseconds since the epoch; none while it's open.
    pub closed_ms: Option<u64>,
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

/// Why a request failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    WorktreeRequired,
    WorktreeNotFound,
    AmbiguousWorktree,
    TerminalNotFound,
    PersonHasControl,
    ControlRequired,
    Exited,
    Timeout,
    InvalidArgument,
    ScopeDenied,
    /// A request id came before with other arguments.
    RequestConflict,
    AppNotRunning,
    /// The daemon doesn't do this yet.
    Unsupported,
    /// Something broke in the daemon; the message says what.
    Internal,
}

impl ErrorCode {
    /// The word a tool's result says it by: the app's tools' (`koyo_app_api::ErrorCode`), which
    /// an agent hears from the same server, so what a name didn't find reads alike whatever it
    /// named. `exited` alone is a terminal's own.
    pub fn word(self) -> &'static str {
        match self {
            ErrorCode::WorktreeRequired | ErrorCode::InvalidArgument => "invalid_input",
            ErrorCode::WorktreeNotFound | ErrorCode::TerminalNotFound => "not_found",
            ErrorCode::AmbiguousWorktree => "ambiguous",
            ErrorCode::PersonHasControl => "person_has_control",
            ErrorCode::ControlRequired => "control_required",
            ErrorCode::Exited => "exited",
            ErrorCode::Timeout => "timeout",
            ErrorCode::ScopeDenied => "scope_denied",
            ErrorCode::RequestConflict => "request_conflict",
            ErrorCode::AppNotRunning => "app_not_running",
            ErrorCode::Unsupported => "unsupported",
            ErrorCode::Internal => "internal",
        }
    }
}

/// What an error names, when a code alone doesn't tell the caller what to do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorDetails {
    /// Who holds control (`person_has_control`, `control_required`).
    Holder { holder: Controller },
    /// The worktrees a selector matched (`ambiguous`).
    Worktrees { paths: Vec<PathBuf> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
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

    /// It as a tool's result carries it, `{ code, message, retryable, details? }`, as the app's
    /// refusals are.
    pub fn value(&self) -> Value {
        let mut value = json!({
            "code": self.code.word(),
            "message": self.message,
            "retryable": self.retryable,
        });
        if let Some(details) = &self.details {
            value["details"] = json!(details);
        }
        value
    }
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for ProtocolError {}
