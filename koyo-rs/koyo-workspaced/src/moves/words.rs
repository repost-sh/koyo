//! What stops a move, in the sentences the person reads (`docs/hosts.md` 4.6): each [`Reason`]
//! worded with the worktree's branch and the two hosts' names in the pool, as the window words
//! them too (`koyo_workspace_control::words`), and what `koyo_git` refuses or fails with taken to
//! its reason.

use koyo_gateway_control::DeviceId;
use koyo_git::{MoveError, Refusal};
use koyo_workspace_control::words::{Named, Naming};
use koyo_workspace_control::{Failure, Operation, Reason, Unmovable};

/// The names a move's sentences use: its branch, and the hosts it moves from and to, with their
/// devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    pub branch: String,
    /// The source's name in the pool.
    pub here: String,
    /// The destination's name in the pool.
    pub there: String,
    /// The source's device.
    pub from: DeviceId,
    /// The destination's device.
    pub to: DeviceId,
}

impl Names {
    /// `reason`, with the sentence the person reads of it.
    pub fn unmovable(&self, reason: Reason) -> Unmovable {
        Unmovable {
            message: reason.sentence(self.naming()),
            reason,
        }
    }

    /// How the move's sentences name its branch and its hosts.
    pub fn naming(&self) -> Naming<'_> {
        Naming {
            branch: &self.branch,
            from: Named::as_is(&self.here),
            to: Named::as_is(&self.there),
            to_device: self.to,
        }
    }

    /// `host`, the source or the destination, behind the other: the release it needs.
    pub fn behind(&self, host: DeviceId, needs: String) -> Unmovable {
        self.unmovable(Reason::Behind { host, needs })
    }

    /// A step that failed part way, in what git or the host said.
    pub fn failed(&self, detail: impl Into<String>) -> Unmovable {
        self.unmovable(Reason::Failed {
            detail: detail.into(),
        })
    }

    /// What `koyo_git` refused or failed with.
    pub fn git(&self, error: MoveError) -> Unmovable {
        match error {
            MoveError::Refused(refusal) => self.unmovable(reason(refusal)),
            MoveError::Failed(error) => self.failed(error.message),
        }
    }

    /// What the service failed with.
    pub fn said(&self, failure: Failure) -> Unmovable {
        self.failed(failure.message)
    }
}

/// A worktree on `branch` already moving, asked to move to `to`.
pub fn moving(branch: &str, to: DeviceId) -> Unmovable {
    unnamed(branch, to, Reason::Moving)
}

/// A move of `branch` that stopped before the hosts it moves between were named, for
/// `detail`.
pub fn stopped(branch: &str, detail: &str) -> Unmovable {
    Unmovable {
        reason: Reason::Failed {
            detail: detail.to_owned(),
        },
        message: format!("Couldn't move {branch}. {detail}"),
    }
}

/// A destination, `to`, that can't be reached.
pub fn offline(to: DeviceId) -> Unmovable {
    unnamed("", to, Reason::Offline)
}

/// `reason`, of a move of `branch` to `to` whose hosts its sentence doesn't name.
fn unnamed(branch: &str, to: DeviceId, reason: Reason) -> Unmovable {
    let naming = Naming {
        branch,
        from: Named::as_is(""),
        to: Named::as_is(""),
        to_device: to,
    };
    Unmovable {
        message: reason.sentence(naming),
        reason,
    }
}

/// The reason `koyo_git` refuses a step with.
pub fn reason(refusal: Refusal) -> Reason {
    match refusal {
        Refusal::UnderWay(operation) => Reason::UnderWay {
            operation: match operation {
                koyo_git::Operation::Merge => Operation::Merge,
                koyo_git::Operation::Rebase => Operation::Rebase,
                koyo_git::Operation::CherryPick => Operation::CherryPick,
                koyo_git::Operation::Revert => Operation::Revert,
            },
        },
        Refusal::Submodules => Reason::Submodules,
        Refusal::LfsFiles => Reason::LfsFiles,
        Refusal::BranchAhead => Reason::BranchAhead,
        Refusal::BranchOpen => Reason::BranchOpen,
        Refusal::ParkedChanged | Refusal::NotParked => Reason::ParkedChanged,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: DeviceId = DeviceId::from_bytes([1; 32]);
    const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

    fn names() -> Names {
        Names {
            branch: "fix-login".into(),
            here: "this Mac".into(),
            there: "buildbox".into(),
            from: HERE,
            to: BUILDBOX,
        }
    }

    #[test]
    fn each_reason_reads_as_the_table_says() {
        let said = |reason| names().unmovable(reason).message;
        let merge = Reason::UnderWay {
            operation: Operation::Merge,
        };
        assert_eq!(said(merge), "Finish the merge in fix-login first.");
        assert_eq!(
            said(Reason::BranchAhead),
            "buildbox has commits on fix-login that this Mac doesn't."
        );
        assert_eq!(
            said(Reason::BranchOpen),
            "buildbox has fix-login open in another worktree."
        );
        assert_eq!(
            said(Reason::ParkedChanged),
            "buildbox's copy of fix-login changed after the work left it."
        );
        let behind = |host| names().behind(host, "1.9".into()).message;
        assert_eq!(behind(BUILDBOX), "Needs Koyo 1.9 or later");
        assert_eq!(behind(HERE), "this Mac needs Koyo 1.9 or later");
        assert_eq!(said(Reason::Offline), "Offline");
        assert_eq!(said(Reason::NoGit), "git isn't installed on buildbox.");
        let failed = names().failed("fatal: bad object");
        assert_eq!(
            failed.message,
            "Couldn't move fix-login to buildbox. fatal: bad object"
        );
    }
}
