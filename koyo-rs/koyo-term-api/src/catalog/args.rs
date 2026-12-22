//! What each operation takes: camelCase, unknown fields refused,
//! each field described for the schema agents read.

use std::collections::BTreeMap;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Handle, LogKind};

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListArgs {
    /// The worktree: `current` (the default: where you run), `main`, a path or a branch.
    pub worktree: Option<String>,
}

/// A program: its argv, or a command line the login shell runs.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum CommandArg {
    Argv(Vec<String>),
    Line(String),
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
pub struct CellsArg {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenArgs {
    /// What to run; left out, the login shell.
    pub command: Option<CommandArg>,
    /// Where to start; the worktree's root unless given.
    pub cwd: Option<PathBuf>,
    pub env: Option<BTreeMap<String, String>>,
    /// The size to pin it at, as `terminal_resize` does.
    pub size: Option<CellsArg>,
    /// The worktree: `current` (the default: where you run), `main`, a path or a branch.
    pub worktree: Option<String>,
    /// Sent again with the same arguments, the first answer comes back and nothing is redone.
    pub request_id: Option<String>,
}

/// What to read: the screen as it looks, or the output stream since a cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadMode {
    #[default]
    Screen,
    Stream,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadSpec {
    /// `screen` (the default) for how it looks now; `stream` for the text written since
    /// `cursor`.
    pub mode: Option<ReadMode>,
    /// Stream only: `nextCursor` from the previous read; left out, the newest output.
    pub cursor: Option<u64>,
    /// Stream only: at most this many bytes, 64 KiB unless given.
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadArgs {
    /// The handle `terminal_open` answered.
    pub terminal: Handle,
    /// `screen` (the default) for how it looks now; `stream` for the text written since
    /// `cursor`.
    pub mode: Option<ReadMode>,
    /// Stream only: `nextCursor` from the previous read; left out, the newest output.
    pub cursor: Option<u64>,
    /// Stream only: at most this many bytes, 64 KiB unless given.
    pub limit: Option<u32>,
}

impl ReadArgs {
    pub fn spec(&self) -> ReadSpec {
        ReadSpec {
            mode: self.mode,
            cursor: self.cursor,
            limit: self.limit,
        }
    }
}

/// What to wait for: a terminal's status, by its own words, or what its screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitFor {
    /// The shell is back at its prompt.
    Prompt,
    /// At its prompt, or no output for a while.
    Quiet,
    /// A command runs.
    Running,
    /// Its program waits for the person.
    NeedsInput,
    /// Its program ended.
    Exited,
    /// `pattern` is on the screen.
    Text,
    /// `pattern` is no longer on the screen.
    Gone,
    /// The screen held still for `stableMs`.
    Stable,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaitSpec {
    #[serde(rename = "for")]
    pub until: WaitFor,
    /// A regular expression, for `text` and `gone`.
    pub pattern: Option<String>,
    /// For `stable`: how long the screen holds still, 1500 ms unless given.
    pub stable_ms: Option<u64>,
    /// 25 s unless given, 10 minutes at most; running out answers `met: false`.
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaitArgs {
    /// The handle `terminal_open` answered.
    pub terminal: Handle,
    #[serde(rename = "for")]
    pub until: WaitFor,
    /// A regular expression, for `text` and `gone`.
    pub pattern: Option<String>,
    /// For `stable`: how long the screen holds still, 1500 ms unless given.
    pub stable_ms: Option<u64>,
    /// 25 s unless given, 10 minutes at most; running out answers `met: false`.
    pub timeout_ms: Option<u64>,
    /// Read the terminal once the wait ends; `{}` reads its screen.
    pub read: Option<ReadSpec>,
}

impl WaitArgs {
    pub fn spec(&self) -> WaitSpec {
        WaitSpec {
            until: self.until,
            pattern: self.pattern.clone(),
            stable_ms: self.stable_ms,
            timeout_ms: self.timeout_ms,
        }
    }
}

/// What to do once the input is written: wait, then read, in the same call.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Then {
    pub wait: Option<WaitSpec>,
    /// `{}` reads the screen.
    pub read: Option<ReadSpec>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SendArgs {
    /// The handle `terminal_open` answered.
    pub terminal: Handle,
    /// Typed as is; a newline is Enter.
    pub text: Option<String>,
    /// Pasted, bracketed when the program asked for bracketed paste.
    pub paste: Option<String>,
    /// Keys by name, pressed after the text: `enter`, `ctrl+c`, `escape`, `up`, `tab`,
    /// `shift+tab`, `f1`…`f12`, `ctrl+shift+p`.
    pub keys: Option<Vec<String>>,
    /// Press Enter last.
    pub enter: Option<bool>,
    /// Then wait, then read, in this call.
    pub then: Option<Then>,
    /// Sent again with the same arguments, the first answer comes back and nothing is resent.
    pub request_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResizeArgs {
    /// The handle `terminal_open` answered.
    pub terminal: Handle,
    /// Columns, 2 to 1000, with `rows`.
    pub cols: Option<u16>,
    /// Rows, 2 to 1000, with `cols`.
    pub rows: Option<u16>,
    /// `true` lets it fill the person's pane again. Not with `cols` and `rows`.
    pub fill: Option<bool>,
    /// Sent again with the same arguments, the first answer comes back and nothing is redone.
    pub request_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloseArgs {
    /// The handle `terminal_open` answered.
    pub terminal: Handle,
    /// Sent again with the same arguments, the first answer comes back and nothing is redone.
    pub request_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LogArgs {
    /// The handle `terminal_open` answered.
    pub terminal: Handle,
    /// `activity` (the default: what people and agents did) or `commands` (what the shell
    /// ran, with exit codes).
    pub kind: Option<LogKind>,
    /// `nextCursor` from the previous call; left out, the newest entries.
    pub cursor: Option<u64>,
    /// At most this many entries, 200 unless given.
    pub limit: Option<u32>,
    /// Commands only: just the ones that failed.
    pub failed: Option<bool>,
}
