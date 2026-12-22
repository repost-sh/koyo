//! A worktree's changes, in its Editor, VS Code's workbench.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::shared::PanePlace;
use crate::{Hints, Operation, Scope};

/// Whose changes to show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangesOpenInput {
    /// The worktree: a checkout path, a branch name, or `current`. Left out, yours, else the
    /// selected one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// Switch the person's window to it. Only when they asked to see it.
    #[serde(default, skip_serializing_if = "super::shared::is_false")]
    pub select: bool,
}

/// `changes_open`: what the worktree changed, in its Editor's Source Control.
#[derive(Debug)]
pub struct ChangesOpen;

impl Operation for ChangesOpen {
    const NAME: &'static str = "changes_open";
    const TITLE: &'static str = "Open changes";
    const SUBJECT: &'static [&'static str] = &["worktree"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str =
        "Shows a worktree's changes in its Editor's Source Control. Answers the Editor's pane.";
    const HINTS: Hints = Hints::CHANGE;
    type Input = ChangesOpenInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Showing the changes in {}", output.summary())
    }
}
