//! What stops a move, in the sentences the person reads (`docs/hosts.md` 4.6): each [`Reason`]
//! worded with the worktree's branch and the names of the hosts it moves between; and why a
//! worktree that's moving can't be removed (6.5). The service says them in
//! [`crate::Unmovable::message`], naming each host as the pool does; the window words them itself
//! from the reason, naming this Mac as the person calls it.

use koyo_gateway_wire::DeviceId;

use crate::moves::{MoveState, Operation, Reason};

/// A host as a move's sentences name it: within a sentence, and at its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Named<'a> {
    pub within: &'a str,
    pub starting: &'a str,
}

impl<'a> Named<'a> {
    /// A host named `name` wherever it's named.
    pub fn as_is(name: &'a str) -> Self {
        Named {
            within: name,
            starting: name,
        }
    }
}

/// What a move's sentences name: its branch, and the hosts it moves from and to, the latter
/// with its device, which tells the host a reason names ([`Reason::Behind`]) as the one it moves
/// to or the one it moves from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Naming<'a> {
    pub branch: &'a str,
    pub from: Named<'a>,
    pub to: Named<'a>,
    pub to_device: DeviceId,
}

impl Reason {
    /// The sentence the person reads of it, of a move named as `naming` says.
    pub fn sentence(&self, naming: Naming<'_>) -> String {
        let Naming {
            branch,
            from,
            to,
            to_device,
        } = naming;
        match self {
            Reason::MainCheckout => {
                format!("{branch} is a main checkout, which stays where it is.")
            }
            Reason::Detached => "Check out a branch in the worktree first.".to_owned(),
            Reason::Offline => "Offline".to_owned(),
            Reason::Behind { host, needs } if *host == to_device => {
                format!("Needs Koyo {needs} or later")
            }
            Reason::Behind { needs, .. } => {
                format!("{} needs Koyo {needs} or later", from.starting)
            }
            Reason::NoGit => format!("git isn't installed on {}.", to.within),
            Reason::UnderWay { operation } => {
                format!("Finish the {} in {branch} first.", operation.name())
            }
            Reason::Submodules => "Koyo can't move a worktree with submodules yet.".to_owned(),
            Reason::LfsFiles => "Koyo can't move a worktree with Git LFS files yet.".to_owned(),
            Reason::BranchAhead => format!(
                "{} has commits on {branch} that {} doesn't.",
                to.starting, from.within
            ),
            Reason::BranchOpen => {
                format!("{} has {branch} open in another worktree.", to.starting)
            }
            Reason::ParkedChanged => {
                format!(
                    "{}'s copy of {branch} changed after the work left it.",
                    to.starting
                )
            }
            Reason::Moving => format!("{branch} is moving already."),
            Reason::Failed { detail } => {
                format!("Couldn't move {branch} to {}. {detail}", to.within)
            }
        }
    }
}

impl MoveState {
    /// Why the worktree of a move in this state, named as `naming` says, can't be removed: while
    /// it waits the move is cancelled first, while it's under way it ends first. None once it
    /// failed, which leaves the worktree as it was.
    pub fn unremovable(&self, naming: Naming<'_>) -> Option<String> {
        let Naming { branch, to, .. } = naming;
        match self {
            MoveState::Waiting { .. } => Some(format!(
                "{branch} waits to move to {}. Cancel the move first.",
                to.within
            )),
            MoveState::Moving => Some(format!("{branch} is moving to {}.", to.within)),
            MoveState::Failed(_) => None,
        }
    }
}

impl Operation {
    /// The operation as a sentence names it.
    pub fn name(self) -> &'static str {
        match self {
            Operation::Merge => "merge",
            Operation::Rebase => "rebase",
            Operation::CherryPick => "cherry-pick",
            Operation::Revert => "revert",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
    const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

    const THIS_MAC: Named<'static> = Named {
        within: "this Mac",
        starting: "This Mac",
    };

    /// A move of fix-login from this Mac to buildbox.
    fn away() -> Naming<'static> {
        Naming {
            branch: "fix-login",
            from: THIS_MAC,
            to: Named::as_is("buildbox"),
            to_device: BUILDBOX,
        }
    }

    /// A move of fix-login from buildbox back to this Mac.
    fn back() -> Naming<'static> {
        Naming {
            from: Named::as_is("buildbox"),
            to: THIS_MAC,
            to_device: THIS,
            ..away()
        }
    }

    #[test]
    fn a_host_behind_is_the_destination_or_named() {
        let behind = |host| Reason::Behind {
            host,
            needs: "1.9".to_owned(),
        };
        assert_eq!(behind(BUILDBOX).sentence(away()), "Needs Koyo 1.9 or later");
        assert_eq!(behind(THIS).sentence(back()), "Needs Koyo 1.9 or later");
        assert_eq!(
            behind(THIS).sentence(away()),
            "This Mac needs Koyo 1.9 or later"
        );
        assert_eq!(
            behind(BUILDBOX).sentence(back()),
            "buildbox needs Koyo 1.9 or later"
        );
    }

    #[test]
    fn this_mac_reads_as_the_person_calls_it_within_a_sentence_and_at_its_start() {
        let (away, back) = (away(), back());
        assert_eq!(
            Reason::BranchAhead.sentence(away),
            "buildbox has commits on fix-login that this Mac doesn't."
        );
        assert_eq!(
            Reason::ParkedChanged.sentence(back),
            "This Mac's copy of fix-login changed after the work left it."
        );
        assert_eq!(
            Reason::NoGit.sentence(back),
            "git isn't installed on this Mac."
        );
    }
}
