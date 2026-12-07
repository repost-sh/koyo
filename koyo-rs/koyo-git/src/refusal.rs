//! What stops a move (`docs/hosts.md` 4.6) as values, which a caller tells apart to offer each its
//! own way on and words as the person reads it: a step that is refused changes nothing.

use crate::command::GitError;

/// Why a step of a move wasn't taken: what stops it, found before anything changed, or git
/// failing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveError {
    Refused(Refusal),
    Failed(GitError),
}

impl From<GitError> for MoveError {
    fn from(error: GitError) -> Self {
        MoveError::Failed(error)
    }
}

/// What stops a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// An operation is under way in the checkout.
    UnderWay(Operation),
    /// The checkout has submodules.
    Submodules,
    /// The checkout has files Git LFS stores.
    LfsFiles,
    /// On a first arrival, the branch is here with commits the tip that arrives lacks.
    BranchAhead,
    /// On a first arrival, the branch is checked out in another worktree here.
    BranchOpen,
    /// The parked copy doesn't hold what was sent from it.
    ParkedChanged,
    /// Nothing is parked here under the copy's name.
    NotParked,
}

/// An operation git stops part way through, which a checkout can have under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl Operation {
    /// The git command that runs it.
    pub fn command(self) -> &'static str {
        match self {
            Operation::Merge => "merge",
            Operation::Rebase => "rebase",
            Operation::CherryPick => "cherry-pick",
            Operation::Revert => "revert",
        }
    }
}
