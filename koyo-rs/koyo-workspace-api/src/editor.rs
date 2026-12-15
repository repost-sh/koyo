//! A worktree's Editor, VS Code's server run where the worktree is (`koyo.workspace.v1.EditorService`):
//! where it stands, as its followers hear it, and what a workbench is asked to show.

/// Where a worktree's Editor stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorState {
    /// Its server starts, or waits for the worktree's container to run before it does.
    Starting { waits_for_container: bool },
    /// Its server runs, since start `start`, letting in the pages that carry `secret`.
    Running { start: u64, secret: String },
    /// Its server doesn't run, and won't until a follow begins again.
    Down(EditorDown),
}

/// Why a worktree's Editor's server doesn't run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorDown {
    /// The host's Koyo has no Editor.
    Missing,
    /// It couldn't start, as the last line its server logged says.
    Failed(String),
    /// It ended.
    Ended,
}

/// What a worktree's Editor is asked to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorShow {
    /// The file at `path`, absolute where the worktree is, at `line` and `column`, each counted
    /// from 1.
    File {
        path: String,
        line: Option<u32>,
        column: Option<u32>,
    },
    /// What changed since the last commit.
    Changes,
}
