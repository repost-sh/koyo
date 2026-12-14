//! Why a call failed: a code each client acts on, and what went wrong as a person reads it. On
//! the wire it's a status of gRPC's own code with a `Failure` among its details
//! (`convert::failure`).

use std::fmt;

use crate::model::Ref;
use crate::new_worktree;

/// Why a call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: Code,
    /// What went wrong, as a person reads it.
    pub message: String,
    /// When a worktree in Cloud was refused for starting from a base whose tip has no `.koyo/`
    /// environment, which Cloud makes none from: that base.
    pub no_environment: Option<Ref>,
}

impl Failure {
    pub fn new(code: Code, message: impl Into<String>) -> Failure {
        Failure {
            code,
            message: message.into(),
            no_environment: None,
        }
    }

    /// The refusal of a worktree in Cloud that starts from `base`, whose tip has no `.koyo/`
    /// environment, in New Worktree's words: "main has no .koyo/ environment. An agent can set
    /// one up."
    pub fn no_environment(base: Ref) -> Failure {
        Failure {
            code: Code::Refused,
            message: new_worktree::no_environment(&base),
            no_environment: Some(base),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// What kind of failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// Git refused or failed, in its own words.
    Git,
    /// The project named isn't one of the host's, or the worktree named isn't one of its.
    NotFound,
    /// What the call gives doesn't read, as a path that isn't absolute.
    Invalid,
    /// Doing it would lose more than the caller was shown: it's to look again first; or a
    /// move is past the point it could be; or the host has no git, and takes no work.
    Refused,
    /// The worktree is moving, or waits to: it can't be removed until the move ends, and while
    /// it waits the person cancels it first. Each client says which from the move as it hears
    /// it, as [`crate::MoveState::unremovable`] words it.
    Moving,
    /// The host failed at its own part, as writing the service's files.
    Internal,
}
