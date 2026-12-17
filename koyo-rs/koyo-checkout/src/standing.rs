//! How a checkout's branch stands, and when each part of that is read: in a round of steps, first
//! as far as git knows without asking the remote, then, once the remote was asked what's new
//! there, again, and last what GitHub says of its pull request. What a round found is good for a
//! while ([`GOOD_FOR`]); another begins once that's over, or on another branch. A commit on the
//! same branch asks nobody: only what git knows is read again ([`Step::committed`]).
//!
//! Nothing here waits: what keeps a branch runs each [`Step`] where it may block, and has what it
//! found taken in, which gives the round's next step. Letting go of a round between two takes no
//! step after the one under way.

use std::time::{Duration, Instant};

use koyo_git::{Checkout as Git, Published};
use koyo_workspace_api::checkout::{Branch, PullRequest, PullRequestState, Standing};

/// How long what a round found of a branch stays good.
pub const GOOD_FOR: Duration = Duration::from_secs(60);

/// What's known of a branch; nothing until it's first read.
#[derive(Debug, Default)]
pub struct Known {
    standing: Option<Standing>,
    /// When the read the branch was last taken from began.
    read_at: Option<Instant>,
}

/// One thing to read of a branch.
#[derive(Debug)]
pub struct Step(Reads);

#[derive(Debug)]
enum Reads {
    /// What git knows, as a round begins.
    Begun,
    /// What's new on the branch's remote, which git then knows.
    Remote,
    /// What git knows, the remote asked.
    Asked,
    /// Its pull request.
    GitHub,
    /// What git knows, after a commit.
    Committed,
}

/// What a step found.
#[derive(Debug)]
pub struct Found(Finds);

#[derive(Debug)]
enum Finds {
    /// How the branch stands, as read from `at` on, by the step `by`.
    Branch { branch: Branch, at: Instant, by: Reads },
    /// The remote was asked, whether it answered or not.
    Fetched,
    /// What GitHub said of the branch's pull request; none when it didn't answer, as a person
    /// offline or signed out gets too, so what it said last holds.
    PullRequest(Option<Answer>),
}

/// What GitHub said: the branch's pull request, if it has one.
#[derive(Debug)]
struct Answer(Option<PullRequest>);

impl Step {
    /// The first step of a round.
    pub fn round() -> Step {
        Step(Reads::Begun)
    }

    /// The one step a commit on the same branch takes.
    pub fn committed() -> Step {
        Step(Reads::Committed)
    }

    /// Reads it of the branch of `git`: it blocks, on git, the remote or GitHub's CLI.
    pub fn run(self, git: &Git) -> Found {
        Found(match self.0 {
            Reads::Remote => {
                if let Err(error) = git.fetch() {
                    log::debug!("couldn't ask {}'s remote: {error}", git.root().display());
                }
                Finds::Fetched
            }
            Reads::GitHub => Finds::PullRequest(
                (git.pull_request().ok()).map(|found| Answer(found.map(pull_request))),
            ),
            by @ (Reads::Begun | Reads::Asked | Reads::Committed) => {
                let at = Instant::now();
                Finds::Branch {
                    branch: branch(&git.published()),
                    at,
                    by,
                }
            }
        })
    }
}

impl Known {
    pub fn standing(&self) -> Option<&Standing> {
        self.standing.as_ref()
    }

    /// Takes in what a step found, unless what's known of it was read since. The step after it,
    /// until its round is over: GitHub is asked where the branch is published and isn't the one
    /// pull requests go into.
    pub fn take(&mut self, Found(found): Found) -> Option<Step> {
        match found {
            Finds::Branch { branch, at, by } => {
                if self.read_at.is_none_or(|read_at| read_at <= at) {
                    self.standing.get_or_insert_default().branch = branch;
                    self.read_at = Some(at);
                }
                match by {
                    Reads::Begun => Some(Step(Reads::Remote)),
                    Reads::Asked => {
                        (branch.published && !branch.on_default).then_some(Step(Reads::GitHub))
                    }
                    Reads::Committed | Reads::Remote | Reads::GitHub => None,
                }
            }
            Finds::Fetched => Some(Step(Reads::Asked)),
            Finds::PullRequest(answer) => {
                if let Some(Answer(pull_request)) = answer {
                    let standing = self.standing.get_or_insert_default();
                    standing.pull_request = pull_request;
                    standing.on_github = true;
                }
                None
            }
        }
    }
}

fn branch(published: &Published) -> Branch {
    Branch {
        remote: published.remote.is_some(),
        published: published.upstream.is_some(),
        ahead: published.ahead,
        behind: published.behind,
        on_default: published.on_default,
    }
}

fn pull_request(found: koyo_git::PullRequest) -> PullRequest {
    PullRequest {
        number: found.number,
        title: found.title,
        state: match found.state {
            koyo_git::PullRequestState::Draft => PullRequestState::Draft,
            koyo_git::PullRequestState::Open => PullRequestState::Open,
            koyo_git::PullRequestState::Merged => PullRequestState::Merged,
            koyo_git::PullRequestState::Closed => PullRequestState::Closed,
        },
        url: found.url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ahead(ahead: u32) -> Branch {
        Branch {
            remote: true,
            published: true,
            ahead,
            ..Branch::default()
        }
    }

    fn read(branch: Branch, at: Instant, by: Reads) -> Found {
        Found(Finds::Branch { branch, at, by })
    }

    #[test]
    fn a_round_asks_the_remote_then_github_and_a_commit_asks_nobody() {
        let mut known = Known::default();
        let now = Instant::now();
        let next = known.take(read(ahead(0), now, Reads::Begun));
        assert!(matches!(next, Some(Step(Reads::Remote))));
        let next = known.take(Found(Finds::Fetched));
        assert!(matches!(next, Some(Step(Reads::Asked))));
        let next = known.take(read(ahead(0), now, Reads::Asked));
        assert!(matches!(next, Some(Step(Reads::GitHub))));
        assert!(known.take(Found(Finds::PullRequest(None))).is_none());
        assert!(known.take(read(ahead(1), now, Reads::Committed)).is_none());
        assert_eq!(known.standing().unwrap().branch, ahead(1));
        let default = Branch {
            on_default: true,
            ..ahead(0)
        };
        let next = known.take(read(default, now, Reads::Asked));
        assert!(next.is_none(), "no pull request comes of the default branch");
    }

    #[test]
    fn a_read_begun_before_the_one_taken_in_changes_nothing() {
        let mut known = Known::default();
        let before = Instant::now();
        known.take(read(ahead(1), before + Duration::from_secs(1), Reads::Committed));
        known.take(read(ahead(0), before, Reads::Asked));
        assert_eq!(known.standing().unwrap().branch, ahead(1));
    }

    #[test]
    fn what_github_said_holds_while_it_doesnt_answer() {
        let opened = PullRequest {
            number: 1,
            title: "Title".to_owned(),
            state: PullRequestState::Open,
            url: "https://example.com".to_owned(),
        };
        let says = |answer| Found(Finds::PullRequest(answer));
        let mut known = Known::default();
        known.take(says(Some(Answer(Some(opened.clone())))));
        known.take(says(None));
        let standing = known.standing().unwrap();
        assert!(standing.on_github && standing.pull_request == Some(opened));
        known.take(says(Some(Answer(None))));
        let standing = known.standing().unwrap();
        assert!(standing.on_github && standing.pull_request.is_none());
    }
}
