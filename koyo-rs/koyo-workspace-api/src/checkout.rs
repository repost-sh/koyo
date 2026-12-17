//! What a worktree's checkout has and how its branch stands, as a follow of it hears it
//! (`FollowCheckout`): how much changed since its last commit, how its branch stands against where
//! it's published, its pull request, and what can be done next with what's committed
//! ([`Standing::next`]), which the Mac offers and the phone says. The wire carries the state; each
//! client words it (`crate::words::checkout`).

use serde::{Deserialize, Serialize};

/// A worktree's checkout as a follow of it hears it: none while the host has none of the worktree
/// among its own files that reads, as of one in a container, which has its own there, or of one
/// removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckoutNow(pub Option<Checkout>);

/// A checkout as it stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checkout {
    /// The files changed since its last commit, one partly staged counted on each side.
    pub files: u32,
    /// The lines added and removed across them.
    pub added: u32,
    pub removed: u32,
    /// How its branch stands, once that's read.
    pub standing: Option<Standing>,
}

/// How a checkout's branch stands against where it's published, and on GitHub.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub branch: Branch,
    pub pull_request: Option<PullRequest>,
    /// Whether GitHub answered, so a pull request can be opened.
    pub on_github: bool,
}

/// A branch against where it's published, as far as git knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Branch {
    /// Whether its repository has a remote it can go to.
    pub remote: bool,
    /// Whether it tracks a branch there, as it does once it's been pushed.
    pub published: bool,
    /// Its commits its upstream hasn't, and its upstream's it hasn't.
    pub ahead: u32,
    pub behind: u32,
    /// Whether it's the branch pull requests go into.
    pub on_default: bool,
}

/// Where a pull request stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullRequestState {
    Draft,
    Open,
    Merged,
    Closed,
}

/// A branch's pull request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub state: PullRequestState,
    pub url: String,
}

/// What can be done with what's committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Publish,
    Push(u32),
    Pull(u32),
    /// Neither can be: its branch and its upstream each have what the other hasn't.
    Diverged {
        ahead: u32,
        behind: u32,
    },
    CreatePullRequest,
}

impl Standing {
    /// What can be done next with what's committed: nothing without a remote, and a new pull
    /// request only where there can be one.
    pub fn next(&self) -> Option<Next> {
        let Branch {
            remote,
            published,
            ahead,
            behind,
            on_default,
        } = self.branch;
        if !remote {
            return None;
        }
        if !published {
            return Some(Next::Publish);
        }
        let lone = self.on_github && self.pull_request.is_none() && !on_default;
        match (ahead, behind) {
            (0, 0) => lone.then_some(Next::CreatePullRequest),
            (ahead, 0) => Some(Next::Push(ahead)),
            (0, behind) => Some(Next::Pull(behind)),
            (ahead, behind) => Some(Next::Diverged { ahead, behind }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing(published: bool, (ahead, behind): (u32, u32)) -> Standing {
        Standing {
            branch: Branch {
                remote: true,
                published,
                ahead,
                behind,
                on_default: false,
            },
            pull_request: None,
            on_github: true,
        }
    }

    #[test]
    fn what_can_be_done_next_goes_by_how_the_branch_stands() {
        assert_eq!(standing(false, (0, 0)).next(), Some(Next::Publish));
        assert_eq!(standing(true, (2, 0)).next(), Some(Next::Push(2)));
        assert_eq!(standing(true, (0, 3)).next(), Some(Next::Pull(3)));
        assert_eq!(
            standing(true, (2, 3)).next(),
            Some(Next::Diverged {
                ahead: 2,
                behind: 3
            })
        );
        assert_eq!(standing(true, (0, 0)).next(), Some(Next::CreatePullRequest));
    }

    #[test]
    fn a_pull_request_is_only_offered_where_there_can_be_a_new_one() {
        let settled = || standing(true, (0, 0));
        let not_github = Standing {
            on_github: false,
            ..settled()
        };
        assert_eq!(not_github.next(), None);
        let mut default_branch = settled();
        default_branch.branch.on_default = true;
        assert_eq!(default_branch.next(), None);
        let opened = PullRequest {
            number: 1,
            title: "Title".to_owned(),
            state: PullRequestState::Open,
            url: "https://example.com".to_owned(),
        };
        let asked = Standing {
            pull_request: Some(opened),
            ..settled()
        };
        assert_eq!(asked.next(), None);
    }

    #[test]
    fn nothing_can_be_done_without_a_remote() {
        let mut lone = standing(false, (0, 0));
        lone.branch.remote = false;
        assert_eq!(lone.next(), None);
    }
}
