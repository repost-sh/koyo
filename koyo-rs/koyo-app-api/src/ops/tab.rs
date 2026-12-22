//! A worktree's tabs: list, open, select, move, close, reopen. Each tab holds panes, laid out
//! by splits (`ops::pane`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::browser::OpenViewport;
use super::shared::{
    Closed, Edge, OpenKind, PaneId, PaneInfo, PanePlace, PaneSpec, PaneTree, count,
};
use crate::{Hints, Operation, Scope};

/// Whose tabs to list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TabListInput {
    /// The worktree: a checkout path, a branch name, or `current`. Left out, yours, else the
    /// selected one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// Every worktree's tabs, and the person's own pages, instead of one worktree's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<bool>,
    /// With `all`, whether the person's own pages are listed too; left out, they are. Who
    /// follows the worktrees' tabs alone says `false`, and isn't told of each page the person
    /// browses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persons: Option<bool>,
}

/// One tab.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    /// Its place among the worktree's tabs, from 0.
    pub index: u32,
    /// Whether the worktree shows it.
    pub selected: bool,
    /// How its panes are laid out.
    pub layout: PaneTree,
    /// Its panes.
    pub panes: Vec<PaneInfo>,
    /// The pane the person is in, of this tab: the one they were in last, else its first.
    pub current: PaneId,
}

/// A worktree's tabs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeTabs {
    /// The worktree's checkout path.
    pub path: String,
    /// The worktree, by its id, as `project_list` names it, whatever host it's on: what tells
    /// two hosts' checkouts at one path apart.
    pub worktree: String,
    /// Its tabs, in order.
    pub tabs: Vec<TabInfo>,
}

/// The person's own pages, which are no worktree's: each a tab of a page, with its `DevTools`
/// beside it while they're detached.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonsTabs {
    /// The pages pinned at the sidebar's head, in the order of their tiles; `selected` the one
    /// shown in place of the worktree's tab.
    pub pinned: Vec<TabInfo>,
    /// Every space's loose pages, each space's in the order of its rows; `index` is a page's
    /// place among its space's, `selected` the one shown.
    pub loose: Vec<TabInfo>,
}

/// The tabs `tab_list` found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TabListOutput {
    /// Each worktree listed, with its tabs.
    pub worktrees: Vec<WorktreeTabs>,
    /// The person's own pages, pinned and loose, listed with every worktree's tabs. The window
    /// tools leave them be; the browser tools need the person's consent for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persons: Option<PersonsTabs>,
}

/// `tab_list`: tabs, panes and their ids.
#[derive(Debug)]
pub struct TabList;

impl Operation for TabList {
    const NAME: &'static str = "tab_list";
    const TITLE: &'static str = "List tabs";
    const SUBJECT: &'static [&'static str] = &["worktree"];
    const SCOPE: Scope = Scope::Read;
    const DESCRIPTION: &'static str = "A worktree's tabs (or every worktree's, with `all`), each with its split layout and panes: id, kind, title, address, a viewer's file, terminal handle, a terminal group's terminals, focus. Pane ids from here address every pane and browser tool. With `all`, `persons` lists the person's own pages, pinned and loose: the window tools refuse them, and the browser tools need the person's consent (browser_claim asks).";
    const HINTS: Hints = Hints::READ;
    type Input = TabListInput;
    type Output = TabListOutput;

    fn summary(output: &TabListOutput) -> String {
        let tabs: usize = output.worktrees.iter().map(|w| w.tabs.len()).sum();
        let panes: usize = (output.worktrees.iter())
            .flat_map(|w| &w.tabs)
            .map(|t| t.panes.len())
            .sum();
        format!(
            "{} with {} in {}",
            count(tabs, "tab", "tabs"),
            count(panes, "pane", "panes"),
            count(output.worktrees.len(), "worktree", "worktrees")
        )
    }
}

/// Where a new tab goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// After the last tab.
    End,
    /// Right after the selected tab.
    Beside,
}

/// A side of a pane a new one goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SplitAt {
    /// The pane, from `tab_list`.
    pub pane: PaneId,
    /// The side of it.
    pub edge: Edge,
}

/// The tab to open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TabOpenInput {
    /// The worktree: a checkout path, a branch name, or `current`. Left out, yours, else the
    /// selected one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// What the tab shows: `terminal`, `browser`, `editor` (the worktree's one Editor, at a
    /// `file` when given), `chat`, `desktop` or `device`.
    pub kind: OpenKind,
    /// A browser tab's address; a blank page when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A browser page's viewport as it opens, as `browser_viewport` sets one: `{ width,
    /// height }` for responsive mode at that size, `{ device }` for a phone or tablet, or
    /// `{ fill: true }` to fill the pane. Left out, the person's default in Settings → MCP
    /// server: responsive mode at 1440 × 900 unless they changed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<OpenViewport>,
    /// The file the Editor shows, absolute or relative to the worktree; a picture, a drawing
    /// or a PDF opens in a tab of its own instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The line to show in the file, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The column on that line, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// With `kind: terminal`, the terminal's handle, as `terminal_open` answered it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    /// With `kind: chat`, an existing chat to show, by its id from `chat_list`, instead of a
    /// new one; it must work in the same worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// `end` (the default) or `beside` the selected tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// Open it beside this pane, in its tab, instead of in a tab of its own; `worktree` and
    /// `place` are the pane's then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<SplitAt>,
    /// Switch the person's window to it. Only when they asked to see it.
    #[serde(default, skip_serializing_if = "super::shared::is_false")]
    pub select: bool,
}

impl TabOpenInput {
    /// What the new pane shows.
    pub fn spec(&self) -> PaneSpec {
        PaneSpec {
            kind: self.kind,
            url: self.url.clone(),
            file: self.file.clone(),
            line: self.line,
            column: self.column,
            terminal: self.terminal.clone(),
            chat: self.chat.clone(),
            viewport: self.viewport.clone(),
        }
    }
}

/// `tab_open`: a new tab of a kind.
#[derive(Debug)]
pub struct TabOpen;

impl Operation for TabOpen {
    const NAME: &'static str = "tab_open";
    const TITLE: &'static str = "Open tab";
    const SUBJECT: &'static [&'static str] = &["kind", "url", "file", "terminal"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Opens a tab: a `browser` page at `url`, a `file` in the worktree's one `editor` (a picture or a PDF in a tab of its own), a `chat`, the agent `desktop`, a `device` picker, or a `terminal` that's open already. `split` puts it beside a pane instead. terminal_open opens new terminals, chat_create new chats with something to do, device_open a device. Answers the pane's id and tab.";
    const HINTS: Hints = Hints::CHANGE;
    type Input = TabOpenInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Opened {}", output.summary())
    }
}

/// The pane to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TabSelectInput {
    /// The pane, from `tab_list`.
    pub pane: PaneId,
}

/// `tab_select`: show a pane.
#[derive(Debug)]
pub struct TabSelect;

impl Operation for TabSelect {
    const NAME: &'static str = "tab_select";
    const TITLE: &'static str = "Show a tab";
    const SUBJECT: &'static [&'static str] = &["pane"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Switches the person's window to the tab holding `pane` and gives the pane the keyboard. Only when they asked to see it: tools work on what isn't shown.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = TabSelectInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Showing {}", output.summary())
    }
}

/// The tab to move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TabMoveInput {
    /// A pane of the tab, from `tab_list`.
    pub pane: PaneId,
    /// The tab's place after the move, from 0; past the end means last.
    pub to: u32,
}

/// `tab_move`: reorder tabs.
#[derive(Debug)]
pub struct TabMove;

impl Operation for TabMove {
    const NAME: &'static str = "tab_move";
    const TITLE: &'static str = "Move tab";
    const SUBJECT: &'static [&'static str] = &["pane"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str =
        "Moves the tab holding `pane` to another place among its worktree's tabs.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = TabMoveInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Moved to {}", output.summary())
    }
}

/// The tab or pane to close.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloseInput {
    /// The pane, from `tab_list`.
    pub pane: PaneId,
    /// Close even with a chat at work, stopping it. Needs the destructive scope, and the person
    /// confirms it in the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discard: Option<bool>,
}

impl CloseInput {
    /// Whether the call may stop chats at work.
    pub fn discards(&self) -> bool {
        self.discard == Some(true)
    }
}

/// `tab_close`: close a tab and its panes.
#[derive(Debug)]
pub struct TabClose;

impl Operation for TabClose {
    const NAME: &'static str = "tab_close";
    const TITLE: &'static str = "Close tab";
    const SUBJECT: &'static [&'static str] = &["pane"];
    const SCOPE: Scope = Scope::Navigate;
    const ALSO: &'static [Scope] = &[Scope::Destructive];
    const DESCRIPTION: &'static str = "Closes the tab holding `pane`, with all its panes. Its terminals keep running in the daemon while tab_reopen can bring it back, the 25 latest closes, but closing a chat's tab stops the chat, unless another tab shows it. Answers `reopen`, which tab_reopen takes to bring the tab back where it was. Refuses with chat_at_work, listing the chats, when a chat in it is working, unless `discard: true`, which needs the destructive scope and the person's confirmation.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = CloseInput;
    type Output = Closed;

    fn summary(_: &Closed) -> String {
        "Closed the tab".to_owned()
    }

    fn needs_also(input: &CloseInput) -> bool {
        input.discards()
    }
}

/// What to bring back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TabReopenInput {
    /// A close to undo, as `tab_close` or `pane_close` answered it in `reopen`: that tab or
    /// pane back where it was. Left out, the worktree tab or pane closed last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<u64>,
}

/// `tab_reopen`: a closed worktree tab or pane back.
#[derive(Debug)]
pub struct TabReopen;

impl Operation for TabReopen {
    const NAME: &'static str = "tab_reopen";
    const TITLE: &'static str = "Reopen closed tab";
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Brings back what a close took: with `closed`, the tab or pane a tab_close or pane_close answered that `reopen` for, where it was (a pane back in its split, or in a tab of its own when its split is gone); without, the worktree tab or pane closed last, as ⇧⌘T does. A loose page the person closed stays closed.";
    const HINTS: Hints = Hints::CHANGE;
    type Input = TabReopenInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Reopened {}", output.summary())
    }
}
