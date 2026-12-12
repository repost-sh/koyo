//! Files in a worktree's Editor, VS Code's workbench, and the worktree's changes in it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::shared::PanePlace;
use crate::{Hints, Operation, Scope};

/// The file to open, and where.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileOpenInput {
    /// The file, absolute or relative to the worktree.
    pub path: String,
    /// The line to show, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The column on that line, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// The worktree: a checkout path, a branch name, or `current`. Left out, yours, else the
    /// selected one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// Show the file's tab, switching the window to its worktree, and give it the keyboard. Left out, the person's choice in Settings → MCP server decides, and by
    /// default it only joins its worktree's tabs. Pass true only when the person asked to see
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select: Option<bool>,
}

/// `file_open`: a file in the worktree's Editor.
#[derive(Debug)]
pub struct FileOpen;

impl Operation for FileOpen {
    const NAME: &'static str = "file_open";
    const TITLE: &'static str = "Open file";
    const SUBJECT: &'static [&'static str] = &["path"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Opens a file in its worktree's Editor, VS Code's workbench in the worktree's one Editor tab, the cursor at a line and column; a picture, a drawing or a PDF opens in a tab of its own instead, or the one it has. Answers the pane it's in. The window shows it only with `select: true`, or with `select` left out when the person chose in Settings to see what agents open. Doesn't change the file.";
    const HINTS: Hints = Hints::CHANGE;
    type Input = FileOpenInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Opened the file in {}", output.summary())
    }
}

/// Whose changes to show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangesOpenInput {
    /// The worktree: a checkout path, a branch name, or `current`. Left out, yours, else the
    /// selected one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// Show the Editor's tab, switching the window to its worktree. Left out, the person's
    /// choice in Settings → MCP server decides, and by default it only joins its worktree's
    /// tabs. Pass true only when the person asked to see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select: Option<bool>,
}

/// `changes_open`: what the worktree changed, in its Editor's Source Control.
#[derive(Debug)]
pub struct ChangesOpen;

impl Operation for ChangesOpen {
    const NAME: &'static str = "changes_open";
    const TITLE: &'static str = "Open changes";
    const SUBJECT: &'static [&'static str] = &["worktree"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Shows a worktree's changes in its Editor's Source Control, VS Code's workbench in the worktree's one Editor tab. Answers the Editor's pane. The window shows it only with `select: true`, or with `select` left out when the person chose in Settings to see what agents open.";
    const HINTS: Hints = Hints::CHANGE;
    type Input = ChangesOpenInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Showing the changes in {}", output.summary())
    }
}
