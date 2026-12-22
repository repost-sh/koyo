//! Types more than one domain uses: panes and their layout, projects and worktrees, where a
//! pane landed, and what closing did.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::browser::OpenViewport;

/// A pane's id: stable while the app runs, listed by `tab_list`.
pub type PaneId = u64;

/// The input of an operation that takes no arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}

/// What a pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PaneKind {
    /// A terminal the daemon runs.
    Terminal,
    /// A browser page.
    Browser,
    /// The worktree's Editor, VS Code's workbench: one on each worktree. Opening it again
    /// gives the pane there is.
    Editor,
    /// A picture, a drawing or a PDF, shown as what it is: opened with kind `editor` and its
    /// `file` (`OpenKind`).
    Viewer,
    /// A chat.
    Chat,
    /// The agent desktop: one, shown live. Opening it again gives the pane there is.
    Desktop,
    /// A device: an iPhone or iPad simulator, live; opened as the picker. One tab per device.
    Device,
    /// A new tab not yet anything: the launcher, until what's picked in it takes its place.
    Launcher,
    /// A worktree's terminal group: the terminals opened on it, one shown at a time, listed in
    /// its `terminals`. One on each worktree; opening a terminal adds it there.
    TerminalGroup,
}

impl PaneKind {
    /// The wire identifier, as serialized.
    pub fn id(self) -> &'static str {
        match self {
            PaneKind::Terminal => "terminal",
            PaneKind::Browser => "browser",
            PaneKind::Editor => "editor",
            PaneKind::Viewer => "viewer",
            PaneKind::Chat => "chat",
            PaneKind::Desktop => "desktop",
            PaneKind::Device => "device",
            PaneKind::Launcher => "launcher",
            PaneKind::TerminalGroup => "terminal_group",
        }
    }
}

/// What a new pane shows, as `tab_open` opens it: a pane of any kind but a
/// viewer's, which the Editor's kind opens for a picture, a drawing or a PDF.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OpenKind {
    /// A terminal that's open, by its handle.
    Terminal,
    /// A browser page.
    Browser,
    /// The worktree's Editor, VS Code's workbench: one on each worktree. Opening it again
    /// gives the pane there is.
    Editor,
    /// A chat.
    Chat,
    /// The agent desktop: one, shown live. Opening it again gives the pane there is.
    Desktop,
    /// A device: an iPhone or iPad simulator, live; opened as the picker. One tab per device.
    Device,
    /// A new tab not yet anything: the launcher, until what's picked in it takes its place.
    Launcher,
}

impl OpenKind {
    /// The wire identifier, as serialized.
    pub fn id(self) -> &'static str {
        match self {
            OpenKind::Terminal => "terminal",
            OpenKind::Browser => "browser",
            OpenKind::Editor => "editor",
            OpenKind::Chat => "chat",
            OpenKind::Desktop => "desktop",
            OpenKind::Device => "device",
            OpenKind::Launcher => "launcher",
        }
    }
}

/// Which way a split lays its two sides out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Side by side.
    Row,
    /// One above the other.
    Column,
}

/// A side of a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// One pane of a tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PaneInfo {
    /// The pane's id.
    pub pane: PaneId,
    /// What it shows.
    pub kind: PaneKind,
    /// Its title, as its tab shows it.
    pub title: String,
    /// A browser pane's address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A viewer's file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// A terminal pane's handle (`term_…`), for the `terminal_*` tools: the one a terminal group
    /// shows; a chat's pane's too when the chat runs in its provider's own CLI, which that
    /// terminal draws.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    /// A chat's pane's chat, once it has one: its id, as `chat_list` lists it, or, when it runs
    /// in its provider's own CLI, that chat's. A new chat has none until its first message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// Whether it's the pane the person is in: it has the keyboard, or had it last.
    pub focused: bool,
    /// A terminal group's terminals, in its order: those the daemon runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terminals: Vec<GroupedTerminal>,
}

/// A terminal of a terminal group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupedTerminal {
    /// Its handle (`term_…`), for the `terminal_*` tools.
    pub terminal: String,
    /// Its title, as the group lists it: the one its program set, else what it runs.
    pub title: String,
}

/// How a tab's panes are laid out: a pane, or a split of two layouts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PaneTree {
    /// A split: `first` left of or above `second`.
    Split {
        /// Which way the sides are laid out.
        axis: Axis,
        /// The share of the split `first` takes, between 0 and 1.
        ratio: f64,
        /// The left or top side.
        first: Box<PaneTree>,
        /// The right or bottom side.
        second: Box<PaneTree>,
    },
    /// One pane.
    Pane {
        /// The pane's id.
        pane: PaneId,
    },
}

/// A worktree of a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    /// What it's known by on every host, whatever folder git moves it to.
    pub id: String,
    /// The checkout's path.
    pub path: String,
    /// What it has checked out: `branch`, or `detached` with its `commit`.
    #[serde(flatten)]
    pub head: Head,
    /// Whether it's the project's main checkout.
    pub main: bool,
    /// Whether the window shows it.
    pub selected: bool,
    /// How many tabs it has open.
    pub tabs: u32,
    /// How many terminals it has.
    pub terminals: u32,
}

/// What a checkout has checked out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(into = "HeadFields", try_from = "HeadFields")]
#[schemars(with = "HeadFields")]
pub enum Head {
    /// A branch, by its short name.
    Branch(String),
    /// A commit, by its full hash: `HEAD` is detached.
    Detached(String),
}

/// A checkout's head as its JSON says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HeadFields {
    /// The branch checked out; absent when detached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Whether `HEAD` is detached.
    #[serde(default, skip_serializing_if = "is_false")]
    pub detached: bool,
    /// The commit checked out, when `HEAD` is detached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

impl From<Head> for HeadFields {
    fn from(head: Head) -> HeadFields {
        match head {
            Head::Branch(branch) => HeadFields {
                branch: Some(branch),
                detached: false,
                commit: None,
            },
            Head::Detached(commit) => HeadFields {
                branch: None,
                detached: true,
                commit: Some(commit),
            },
        }
    }
}

impl TryFrom<HeadFields> for Head {
    type Error = String;

    fn try_from(fields: HeadFields) -> Result<Head, String> {
        match fields {
            HeadFields {
                branch: Some(branch),
                detached: false,
                commit: None,
            } => Ok(Head::Branch(branch)),
            HeadFields {
                branch: None,
                detached: true,
                commit: Some(commit),
            } => Ok(Head::Detached(commit)),
            _ => Err("a head is a branch, or detached at a commit".to_owned()),
        }
    }
}

/// A project in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    /// The main checkout's path.
    pub path: String,
    /// Its name, as the sidebar shows it.
    pub name: String,
    /// Whether the window shows it.
    pub selected: bool,
    /// Why it can't be read, when it can't.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Its worktrees in the order the sidebar lists them, the main checkout first until the
    /// person moves one.
    pub worktrees: Vec<WorktreeInfo>,
    /// What it's known by on every host that holds it.
    pub key: ProjectKey,
}

/// What a project is known by on every host that holds it, so the same repository on two hosts
/// is one project.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProjectKey {
    /// Its repository's remote, normalised: `github.com/owner/repo`.
    Remote {
        /// The remote.
        remote: String,
    },
    /// The key a host minted for it, as its repository has no remote, or only one that names a
    /// folder.
    Minted {
        /// The key.
        id: String,
    },
}

/// Where a pane is: its worktree, its tab and itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PanePlace {
    /// The pane's id.
    pub pane: PaneId,
    /// Its tab's index in the worktree, from 0.
    pub tab: u32,
    /// The worktree's checkout path.
    pub worktree: String,
}

impl PanePlace {
    /// "pane 7 in tab 2 of /path".
    pub fn summary(&self) -> String {
        format!(
            "pane {} in tab {} of {}",
            self.pane, self.tab, self.worktree
        )
    }
}

/// What closing a tab or a pane did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Closed {
    /// What `tab_reopen` takes as `closed` to bring back what this closed, where it was, while
    /// Koyo keeps it: the 25 latest closes are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopen: Option<u64>,
}

/// What a new pane shows, from `tab_open`'s fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneSpec {
    pub kind: OpenKind,
    pub url: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
    /// The terminal shown, by its handle.
    pub terminal: Option<String>,
    /// An existing chat to show, by its id, instead of a new one.
    pub chat: Option<String>,
    /// A browser page's viewport as it opens; the person's default when `None`.
    pub viewport: Option<OpenViewport>,
}

/// Who drives something now: an agent by its name, or the person, `person` as JSON says it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", from = "String")]
pub enum Controller {
    /// An agent, by its name.
    Agent(String),
    /// The person.
    Person,
}

impl From<Controller> for String {
    fn from(controller: Controller) -> String {
        match controller {
            Controller::Agent(name) => name,
            Controller::Person => "person".to_owned(),
        }
    }
}

impl From<String> for Controller {
    fn from(said: String) -> Controller {
        if said == "person" {
            Controller::Person
        } else {
            Controller::Agent(said)
        }
    }
}

/// True: what a field an older app's answer lacks reads as, where that's how it behaved.
pub(crate) fn yes() -> bool {
    true
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference"
)]
pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}

/// "1 project" or "3 projects".
pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}
