//! The records a terminal is described by, on the wire and in the daemon's registry.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::protocol::Account;
use crate::title::display_title;
use crate::ulid::Handle;

/// The checkout a terminal belongs to: its canonical path, its repository's main checkout,
/// and what its head was when last read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeRef {
    /// The checkout's folder, canonicalized, so a path through a link is the same checkout.
    pub path: PathBuf,
    /// The repository's main checkout, canonicalized; equals `path` for the main one.
    pub repo_main: PathBuf,
    /// The branch name without `refs/heads/`, or `None` when detached.
    pub branch: Option<String>,
}

impl WorktreeRef {
    /// What the sidebar and the lists call it: the branch, else the folder's name.
    pub fn display_name(&self) -> String {
        self.branch.clone().unwrap_or_else(|| {
            self.path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
    }

    pub fn is_main(&self) -> bool {
        self.path == self.repo_main
    }
}

/// How a caller names a worktree, the same words the Orca CLI takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selector {
    /// The caller's own checkout: its cwd resolved upward to the nearest worktree root.
    Current,
    /// The main checkout of the caller's project.
    Main,
    Path(PathBuf),
    Branch(String),
    /// The checkout folder's name.
    Name(String),
}

impl Selector {
    /// Parses `current`, `main`, `path:<p>`, `branch:<b>`, `name:<n>`; a bare value that
    /// looks like a path is a path, anything else a branch.
    pub fn parse(text: &str) -> Selector {
        match text {
            "current" | "active" => Selector::Current,
            "main" => Selector::Main,
            other => {
                if let Some(path) = other.strip_prefix("path:") {
                    Selector::Path(PathBuf::from(path))
                } else if let Some(branch) = other.strip_prefix("branch:") {
                    Selector::Branch(branch.to_owned())
                } else if let Some(name) = other.strip_prefix("name:") {
                    Selector::Name(name.to_owned())
                } else if other.starts_with('/') || other.starts_with('~') || other.starts_with('.')
                {
                    Selector::Path(PathBuf::from(other))
                } else {
                    Selector::Branch(other.to_owned())
                }
            }
        }
    }
}

/// The grid's size in cells and the cell's size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
    pub cell_width_px: u32,
    pub cell_height_px: u32,
}

impl Size {
    /// A grid with no cell size known.
    pub const fn cells(cols: u16, rows: u16) -> Size {
        Size {
            cols,
            rows,
            cell_width_px: 0,
            cell_height_px: 0,
        }
    }
}

impl Default for Size {
    fn default() -> Self {
        Size::cells(80, 24)
    }
}

/// The columns and the rows a pinned size may have, each: agent-terminal's limits, so a size
/// that works there works here.
pub const PIN_CELLS: std::ops::RangeInclusive<u16> = 2..=1000;

/// Why `cols` × `rows` can't be pinned, when a side is outside `PIN_CELLS`.
pub fn pin_cells_error(cols: u16, rows: u16) -> Option<String> {
    if PIN_CELLS.contains(&cols) && PIN_CELLS.contains(&rows) {
        return None;
    }
    Some(format!(
        "cols and rows are each {} to {}; {cols}x{rows} isn't",
        PIN_CELLS.start(),
        PIN_CELLS.end()
    ))
}

/// `cols` × `rows`, each side brought within `PIN_CELLS`.
pub fn clamp_pin_cells(cols: u16, rows: u16) -> (u16, u16) {
    let within = |count: u16| count.clamp(*PIN_CELLS.start(), *PIN_CELLS.end());
    (within(cols), within(rows))
}

/// A size pinned on a terminal for every viewer, and who pinned it: the person in the app or
/// an agent through its relay. It lasts as long as the session that set it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pinned {
    pub cols: u16,
    pub rows: u16,
    pub by: Actor,
}

/// Who did something: a person at the app, an agent through the MCP, or Koyo itself, the daemon
/// or a service of Koyo's (`ClientKind::Koyo`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Actor {
    pub kind: ActorKind,
    /// `human`, `daemon`, or `<client name>:<session id>` for an agent.
    pub id: String,
    /// What the UI calls it: "you", "Claude Code".
    pub label: String,
}

impl Actor {
    pub fn system() -> Actor {
        Actor {
            kind: ActorKind::System,
            id: "daemon".into(),
            label: "Koyo".into(),
        }
    }

    /// Whether this actor is a person connected from a phone.
    pub fn is_mobile(&self) -> bool {
        self.kind == ActorKind::Human && self.id.starts_with("mobile:")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Human,
    Agent,
    System,
}

/// What the program in the terminal is up to, derived in the daemon. A word this build doesn't
/// know isn't one: what says it is refused.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    /// The shell is at its prompt, as its marks say.
    Prompt,
    /// A program that makes no marks has written nothing for a while.
    Quiet,
    NeedsInput,
    Exited,
    /// Starting: nothing is known yet.
    #[default]
    Unknown,
}

impl Status {
    /// How a person reads it: in the app's tab and panel, and in what the MCP's tools say.
    pub fn words(self) -> &'static str {
        match self {
            Status::Unknown => "starting",
            Status::Running => "running",
            Status::Prompt => "at the prompt",
            Status::Quiet => "quiet",
            Status::NeedsInput => "needs input",
            Status::Exited => "exited",
        }
    }

    /// Whether the program waits: its shell at the prompt, or quiet.
    pub fn idle(self) -> bool {
        matches!(self, Status::Prompt | Status::Quiet)
    }
}

/// A progress bar a program reports (OSC 9;4), shown on the tab until it's removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    Percent(u8),
    Indeterminate,
    Error(Option<u8>),
    Paused(Option<u8>),
}

/// Who may write to a terminal.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Control {
    pub holder: Option<Controller>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Controller {
    /// A person took the terminal with Take control; agents stay out until the person gives it
    /// back.
    Human { actor: Actor, since_ms: u64 },
    /// An agent holds a lease it renews by acting; it lapses at `lease_until_ms`.
    Agent {
        actor: Actor,
        since_ms: u64,
        lease_until_ms: u64,
    },
}

impl Controller {
    pub fn actor(&self) -> &Actor {
        match self {
            Controller::Human { actor, .. } | Controller::Agent { actor, .. } => actor,
        }
    }
}

/// How a terminal's process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exit {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    /// The daemon restarted under it, so nothing is known of how it ended.
    pub daemon_restart: bool,
    /// When it ended, in milliseconds since the epoch (`ulid::now_ms`) by its daemon's clock; for
    /// one the daemon restarted under, when the daemon found it ended. Not known for one an older
    /// daemon ended.
    #[serde(default)]
    pub ended_ms: Option<u64>,
}

impl Exit {
    /// How a terminal's process ended now, by its daemon's clock: with `code` or killed by
    /// `signal`, or, `daemon_restart`, under a daemon that restarted. Every exit a daemon says
    /// is made so, stamped with when it ended.
    pub fn now(code: Option<i32>, signal: Option<i32>, daemon_restart: bool) -> Self {
        Exit {
            code,
            signal,
            daemon_restart,
            ended_ms: Some(crate::ulid::now_ms()),
        }
    }
}

/// The chat a terminal runs: a provider's own CLI, as the chat `id` the app minted for it.
/// Only the app stamps a terminal with one, and the daemon only keeps it, so a terminal that
/// no tab shows comes back as that chat and never as a shell.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CliChat {
    pub provider: String,
    pub id: String,
}

impl CliChat {
    /// The variable that holds a chat's id in the environment of the CLI it runs, which the
    /// CLI hands to the hooks, commands and servers it starts in turn.
    pub const ENV: &str = "KOYO_CLI_CHAT";
    /// The subcommand of `koyo` that runs a chat's CLI, and its words: `koyo cli-chat run
    /// <provider> <chat id> --data-dir <folder> --cwd <folder>`.
    pub const SUBCOMMAND: &str = "cli-chat";
    pub const RUN: &str = "run";
    pub const DATA_DIR: &str = "--data-dir";
    pub const CWD: &str = "--cwd";

    /// What the chat's terminal runs, the first time and every time after: `koyo`, asked to run
    /// the chat of the folder `cwd` on the host whose data folder is `data_dir`, here or in the
    /// worktree's container `cwd` is in. It says nothing of how the CLI starts, which `koyo
    /// cli-chat run` asks the host each time, so it's right for as long as the chat lasts.
    pub fn command(&self, koyo: &Path, data_dir: &Path, cwd: &Path) -> Vec<String> {
        vec![
            koyo.to_string_lossy().into_owned(),
            CliChat::SUBCOMMAND.to_owned(),
            CliChat::RUN.to_owned(),
            self.provider.clone(),
            self.id.clone(),
            CliChat::DATA_DIR.to_owned(),
            data_dir.to_string_lossy().into_owned(),
            CliChat::CWD.to_owned(),
            cwd.to_string_lossy().into_owned(),
        ]
    }
}

/// When a terminal's daemon closes it once its program ended, as whoever opened it, or ran it
/// again, chose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseAfterExit {
    /// Never: it stays until it's closed.
    #[default]
    Never,
    /// This long after its program ended: as it ends, for none.
    After(Duration),
}

/// Everything the daemon keeps about a terminal; the registry's row and the wire's summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalRecord {
    pub handle: Handle,
    pub worktree: Option<WorktreeRef>,
    /// The title its program set, when it set one.
    pub title: Option<String>,
    /// Where the shell is, as it last reported, else where it was spawned.
    pub cwd: PathBuf,
    /// The folder whose place it runs in at every launch, this machine or a worktree's
    /// container: its worktree's, or for a terminal of none the one it was opened in. Set as it's
    /// made; what its program says of its folder moves `cwd`, never this. Older records leave it
    /// out, and the daemon that reads them gives them one.
    #[serde(default)]
    pub runs_in: PathBuf,
    /// The program; empty means the login shell.
    pub command: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// Whether its program runs as the account in use. Older records leave it out, and theirs do.
    #[serde(default)]
    pub account: Account,
    pub size: Size,
    pub created_ms: u64,
    pub created_by: Actor,
    /// Bumps on every spawn of the terminal's process.
    pub incarnation: u32,
    pub pid: Option<u32>,
    pub exit: Option<Exit>,
    pub status: Status,
    /// What the status came from that the status doesn't say, in words for a person: "output",
    /// "bell", "code 1"; nothing when the status says it all, as a shell's marks do.
    pub status_reason: String,
    /// The last command's exit code, from the shell's OSC 133 D.
    pub last_exit: Option<i32>,
    pub progress: Option<Progress>,
    pub control: Control,
    pub attached_clients: u32,
    pub last_output_ms: u64,
    /// The size pinned on it, which every viewer shows, while the session that set it lasts.
    #[serde(default)]
    pub pinned: Option<Pinned>,
    /// The chat it runs, when it runs a provider's CLI as one.
    #[serde(default)]
    pub chat: Option<CliChat>,
    /// What it runs, as a person reads it: the shell's name for the login shell, the line for a
    /// line, the program and its arguments, the provider for a chat. Set by the daemon as it
    /// opens it, and as it runs it again. Older records leave it out, and the daemon that reads
    /// them gives them one.
    #[serde(default)]
    pub runs: String,
    /// The process of its worktree's `.koyo/koyo.yml` it runs, when Koyo runs one in it.
    #[serde(default)]
    pub process: Option<String>,
    /// When its daemon closes it once its program ended. Older records leave it out, and are
    /// never closed for it.
    #[serde(default)]
    pub close_after_exit: CloseAfterExit,
    /// The version of the last event its daemon said of it (`Event::version`): a client that has
    /// the record applies only the events after. Every daemon counts its own from its start, so
    /// one that reads its registry starts each record it remembers at none. Older records leave
    /// it out.
    #[serde(default)]
    pub version: u64,
}

impl TerminalRecord {
    /// What it's called wherever it's shown ([`display_title`]).
    pub fn display_title(&self) -> &str {
        display_title(self.title.as_deref(), &self.runs, self.chat.is_some())
    }

    /// Whether `cwd` has left the worktree the terminal belongs to.
    pub fn outside_worktree(&self) -> bool {
        self.worktree
            .as_ref()
            .is_some_and(|worktree| !self.cwd.starts_with(&worktree.path))
    }
}

/// A record as a list shows it, with the last non-blank screen line for a preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSummary {
    pub record: TerminalRecord,
    pub preview: String,
}

/// The nearest ancestor of `path` holding a `.git` entry (a folder for a main checkout, a
/// file for a linked worktree), canonicalized; `None` outside any checkout.
pub fn worktree_root(path: &Path) -> Option<PathBuf> {
    let start = std::fs::canonicalize(path).ok()?;
    start
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_parse_the_orca_words() {
        assert_eq!(Selector::parse("current"), Selector::Current);
        assert_eq!(Selector::parse("active"), Selector::Current);
        assert_eq!(Selector::parse("main"), Selector::Main);
        assert_eq!(
            Selector::parse("path:/tmp/x"),
            Selector::Path("/tmp/x".into())
        );
        assert_eq!(Selector::parse("/tmp/x"), Selector::Path("/tmp/x".into()));
        assert_eq!(
            Selector::parse("branch:feat/a"),
            Selector::Branch("feat/a".into())
        );
        assert_eq!(Selector::parse("feat/a"), Selector::Branch("feat/a".into()));
        assert_eq!(
            Selector::parse("name:feat-a"),
            Selector::Name("feat-a".into())
        );
    }

    /// A word for a status this build doesn't have, as `idle` was, is refused rather than read
    /// as another, so a list asked for such terminals isn't answered as if for others.
    #[test]
    fn a_status_word_this_build_doesnt_know_is_refused() {
        let read = |word: &str| serde_json::from_value::<Status>(serde_json::json!(word)).ok();
        assert_eq!(read("prompt"), Some(Status::Prompt));
        assert_eq!(read("idle"), None);
    }

    #[test]
    fn worktree_names_itself_by_branch_then_folder() {
        let detached = WorktreeRef {
            path: "/w/feat-x".into(),
            repo_main: "/w/main".into(),
            branch: None,
        };
        assert_eq!(detached.display_name(), "feat-x");
        assert!(!detached.is_main());
        let main = WorktreeRef {
            path: "/w/main".into(),
            repo_main: "/w/main".into(),
            branch: Some("main".into()),
        };
        assert_eq!(main.display_name(), "main");
        assert!(main.is_main());
    }

    #[test]
    fn finds_the_worktree_root_of_this_checkout() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = worktree_root(here).expect("this crate is in a checkout");
        assert!(root.join("koyo-rs/Cargo.toml").exists());
        assert!(root.join(".git").exists());
        assert_eq!(worktree_root(Path::new("/")), None);
    }
}
