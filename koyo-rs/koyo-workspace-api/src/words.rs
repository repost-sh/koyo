//! What stops a move, in the sentences the person reads (`docs/hosts.md` 4.6): each [`Reason`]
//! worded with the worktree's branch and the names of the hosts it moves between; and why a
//! worktree that's moving can't be removed (6.5). The wire carries the reason alone; each client
//! words it here, naming each host as it calls it: the window this Mac as "this Mac". A host's
//! readiness for Cloud is worded here too (`cloud`, `docs/cloud.md` 6.6), how a worktree's
//! container stands on its row (`container`, 6.1), and an environment's setup on its row and in
//! its panel, and its save in the panel (`environment`, 4.2, 6.3), and how a step under way goes
//! beside it (`pace`). What deleting a worktree loses and does is worded here too (`deleting`), and
//! what a checkout changed and how its branch stands (`checkout`).

pub mod checkout;
mod cloud;
pub mod container;
pub mod deleting;
mod environment;
mod pace;

use koyo_pool_api::DeviceId;

use crate::cloud::Readiness;
use crate::moves::{MoveState, Operation, Reason};

/// A host as a move's sentences name it: within a sentence, and at its start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub within: String,
    pub starting: String,
}

impl Named {
    /// A host named `name` wherever it's named.
    pub fn as_is(name: impl Into<String>) -> Self {
        let name = name.into();
        Named {
            within: name.clone(),
            starting: name,
        }
    }
}

/// What a move's sentences name: its branch, and the hosts it moves from and to, the latter
/// with its device in the pool, which tells the host a reason names ([`Reason::Behind`]) as the
/// one it moves to or the one it moves from: none for a host in no pool, which no reason names
/// behind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Naming {
    pub branch: String,
    pub from: Named,
    pub to: Named,
    pub to_device: Option<DeviceId>,
}

impl Reason {
    /// The sentence the person reads of it, of a move named as `naming` says.
    pub fn sentence(&self, naming: &Naming) -> String {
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
            Reason::Behind { host, needs } if Some(*host) == *to_device => {
                format!("Needs Koyo {needs} or later")
            }
            Reason::Behind { needs, .. } => {
                format!("{} needs Koyo {needs} or later", from.starting)
            }
            Reason::NoGit => format!("git isn't installed on {}.", to.within),
            Reason::NotReady {
                readiness: Readiness::NotReady { reason, .. },
            } => format!("{} isn't ready for Cloud: {}", to.within, reason.why()),
            Reason::NotReady { readiness } => readiness.sentence(&to.within),
            Reason::NoEnvironment => {
                format!("{branch} has no .koyo/ environment. Cloud needs one.")
            }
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
    pub fn unremovable(&self, naming: &Naming) -> Option<String> {
        let Naming { branch, to, .. } = naming;
        match self {
            MoveState::Waiting { .. } => Some(format!(
                "{branch} waits to move to {}. Cancel the move first.",
                to.within
            )),
            MoveState::Moving { .. } => Some(format!("{branch} is moving to {}.", to.within)),
            MoveState::Failed { .. } => None,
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
    use crate::cloud::{Readiness, Unready};

    const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
    const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

    fn this_mac() -> Named {
        Named {
            within: "this Mac".to_owned(),
            starting: "This Mac".to_owned(),
        }
    }

    /// A move of fix-login from this Mac to buildbox.
    fn away() -> Naming {
        Naming {
            branch: "fix-login".to_owned(),
            from: this_mac(),
            to: Named::as_is("buildbox"),
            to_device: Some(BUILDBOX),
        }
    }

    /// A move of fix-login from buildbox back to this Mac.
    fn back() -> Naming {
        Naming {
            from: Named::as_is("buildbox"),
            to: this_mac(),
            to_device: Some(THIS),
            ..away()
        }
    }

    #[test]
    fn each_reason_reads_as_the_table_says() {
        let said = |reason: Reason| reason.sentence(&away());
        let merge = Reason::UnderWay {
            operation: Operation::Merge,
        };
        assert_eq!(said(merge), "Finish the merge in fix-login first.");
        assert_eq!(
            said(Reason::BranchOpen),
            "buildbox has fix-login open in another worktree."
        );
        assert_eq!(said(Reason::Offline), "Offline");
        assert_eq!(said(Reason::NoGit), "git isn't installed on buildbox.");
        assert_eq!(
            said(Reason::NoEnvironment),
            "fix-login has no .koyo/ environment. Cloud needs one."
        );
        let preparing = Reason::NotReady {
            readiness: Readiness::Preparing {
                done: Vec::new(),
                step: None,
            },
        };
        assert_eq!(said(preparing), "Preparing buildbox for Cloud");
        let unready = Reason::NotReady {
            readiness: Readiness::NotReady {
                reason: Unready::NoIncus,
                done: Vec::new(),
                failed: None,
            },
        };
        assert_eq!(
            said(unready),
            "buildbox isn't ready for Cloud: Incus doesn't answer there. Run Add Server over SSH \
             again to set it up."
        );
        let failed = Reason::Failed {
            detail: "fatal: bad object".to_owned(),
        };
        assert_eq!(
            said(failed),
            "Couldn't move fix-login to buildbox. fatal: bad object"
        );
    }

    #[test]
    fn a_host_behind_is_the_destination_or_named() {
        let behind = |host| Reason::Behind {
            host,
            needs: "1.9".to_owned(),
        };
        assert_eq!(behind(BUILDBOX).sentence(&away()), "Needs Koyo 1.9 or later");
        assert_eq!(behind(THIS).sentence(&back()), "Needs Koyo 1.9 or later");
        assert_eq!(
            behind(THIS).sentence(&away()),
            "This Mac needs Koyo 1.9 or later"
        );
        assert_eq!(
            behind(BUILDBOX).sentence(&back()),
            "buildbox needs Koyo 1.9 or later"
        );
    }

    #[test]
    fn this_mac_reads_as_the_person_calls_it_within_a_sentence_and_at_its_start() {
        let (away, back) = (away(), back());
        assert_eq!(
            Reason::BranchAhead.sentence(&away),
            "buildbox has commits on fix-login that this Mac doesn't."
        );
        assert_eq!(
            Reason::ParkedChanged.sentence(&back),
            "This Mac's copy of fix-login changed after the work left it."
        );
        assert_eq!(
            Reason::NoGit.sentence(&back),
            "git isn't installed on this Mac."
        );
    }
}
