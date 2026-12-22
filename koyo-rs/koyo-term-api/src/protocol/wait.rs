//! `Wait`: what a client waits for of a terminal, which the terminal's own thread looks for as
//! it changes, and how the wait ended.

use std::time::Duration;

use crate::catalog::args::WaitFor;
use crate::terminal::TerminalRecord;
use crate::ulid::Handle;

/// `Wait`: what to wait for of the terminal `handle`, and for how long at most.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitRequest {
    pub handle: Handle,
    pub until: WaitFor,
    /// The regular expression looked for on the screen, for `Text` and `Gone`.
    pub pattern: Option<String>,
    /// How long the screen holds still, for `Stable`.
    pub stable: Duration,
    /// How long at most: running out answers it unmet.
    pub timeout: Duration,
    /// The end of the terminal's commands log before the input the wait follows, when it follows
    /// input: a wait for `Quiet` or `Prompt` is met only once the input was taken.
    pub after_input: Option<u64>,
}

/// How a wait ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waited {
    /// Whether the terminal was as asked; false when the time ran out first.
    pub met: bool,
    pub elapsed_ms: u64,
    /// The terminal as the wait ended.
    pub record: TerminalRecord,
    /// When it was closed, for one closed while it was waited on or a moment before.
    pub closed_ms: Option<u64>,
    /// Where the pattern was found, for `Text` met.
    pub found: Option<ScreenMatch>,
    /// Whether its program was seen running while it was waited on.
    pub saw_running: bool,
}

/// Where a pattern matched on a screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenMatch {
    pub row: usize,
    /// In characters from the row's start.
    pub col: usize,
    pub text: String,
}
