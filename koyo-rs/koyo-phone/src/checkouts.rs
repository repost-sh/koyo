//! What a worktree's checkout changed, how its branch stands and its pull request, as the host's
//! workspace service reads them (`FollowCheckout`), said in the words of the Mac's details card
//! (`koyo_workspace_api::words::checkout`): what the Mac offers to do next with the branch, the
//! phone says the branch needs. Each is kept followed (`follows`), and is none while it can't be,
//! and while the host has no checkout of the worktree among its own files, as of one in a
//! container.

use std::sync::Arc;

use crossbeam_channel::{Receiver, select};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::words::checkout as words;
use koyo_workspace_api::{self as workspace, Following, PullRequestState, Standing, WorktreeId};
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::follows::{self, Followed, Over, Watching};
use crate::lists;
use crate::shared::Shared;
use crate::update::Update;

/// A worktree's checkout as it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkout {
    /// The lines added and removed across the files changed since its last commit.
    pub added: u32,
    pub removed: u32,
    /// How many files changed: "3 files", "No changes".
    pub changes: String,
    /// What its branch needs next; none while nothing, and until how it stands is read.
    pub next: Option<Next>,
    pub pull_request: Option<PullRequest>,
}

/// A branch's pull request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    /// Which it is: "#12 Fix login".
    pub says: String,
    /// Where it stands, in words: "Open".
    pub stands: String,
    /// Where it stands, which the app colours it by.
    pub state: PullRequestState,
    pub url: String,
}

/// What a checkout's branch needs next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Next {
    pub kind: NextKind,
    /// How the branch stands for it: "2 commits to push".
    pub says: String,
}

/// Which it is, which the app marks it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NextKind {
    Publish,
    Push,
    Pull,
    Diverged,
    CreatePullRequest,
}

impl From<workspace::Next> for Next {
    fn from(next: workspace::Next) -> Next {
        Next {
            kind: match next {
                workspace::Next::Publish => NextKind::Publish,
                workspace::Next::Push(_) => NextKind::Push,
                workspace::Next::Pull(_) => NextKind::Pull,
                workspace::Next::Diverged { .. } => NextKind::Diverged,
                workspace::Next::CreatePullRequest => NextKind::CreatePullRequest,
            },
            says: words::stands(next),
        }
    }
}

impl From<workspace::PullRequest> for PullRequest {
    fn from(pull: workspace::PullRequest) -> PullRequest {
        PullRequest {
            says: words::pull_request(&pull),
            stands: words::pull_request_stands(pull.state).to_owned(),
            state: pull.state,
            url: pull.url,
        }
    }
}

impl From<workspace::Checkout> for Checkout {
    fn from(checkout: workspace::Checkout) -> Checkout {
        let standing = checkout.standing;
        Checkout {
            added: checkout.added,
            removed: checkout.removed,
            changes: words::changes(checkout.files),
            next: standing.as_ref().and_then(Standing::next).map(Into::into),
            pull_request: standing.and_then(|standing| standing.pull_request).map(Into::into),
        }
    }
}

/// Follows the checkout of the worktree `worktree` on `host`, until it's let go.
pub fn follow(shared: &Arc<Shared>, host: DeviceId, worktree: WorktreeId) -> Result<(), PhoneError> {
    follows::follow(shared, &Followed::Checkout { host, worktree })
}

/// Lets go of the checkout of the worktree `worktree` on `host`: nothing more of it is handed on.
pub fn leave(shared: &Shared, host: DeviceId, worktree: WorktreeId) {
    follows::leave(shared, &Followed::Checkout { host, worktree });
}

/// Follows the checkout of the worktree `worktree` on `host`'s workspace service.
pub fn watch(
    phone: &Arc<Shared>,
    host: DeviceId,
    worktree: WorktreeId,
) -> Result<Box<dyn Watching>, PhoneError> {
    let project = lists::project_of(phone, host, &worktree)
        .ok_or_else(|| PhoneError::Failed(format!("{host} lists no worktree {worktree}")))?;
    let client = phone.workspace(host)?;
    let (states, following) = phone.answer(host, client.follow_checkout(&project, &worktree))?;
    Ok(Box::new(Watch {
        host,
        worktree,
        states,
        _following: following,
    }))
}

/// A follow of a checkout under way.
struct Watch {
    host: DeviceId,
    worktree: WorktreeId,
    states: Receiver<Option<workspace::Checkout>>,
    /// What keeps the stream, which is let go with this.
    _following: Following,
}

impl Watching for Watch {
    fn hand_on(
        &self,
        phone: &Shared,
        followed: &Followed,
        woken: &Receiver<()>,
        _on: Option<u64>,
    ) -> Over {
        let mut last = None;
        loop {
            select! {
                recv(self.states) -> state => match state {
                    Ok(checkout) => last = Some(Update::Checkout {
                        host: self.host,
                        worktree: self.worktree.clone(),
                        checkout: checkout.map(Into::into),
                    }),
                    Err(_ended) => return Over::Ended,
                },
                recv(woken) -> _ => {
                    if !phone.follows.follows(followed) {
                        return Over::Stopped;
                    }
                }
                recv(phone.stop) -> _ => return Over::Stopped,
            }
            if let Some(update) = last.clone() {
                phone.feed.update(update);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use koyo_workspace_api::Branch;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_checkout_reaches_the_app_in_the_words_it_shows() {
        let published = Branch {
            remote: true,
            published: true,
            ahead: 2,
            behind: 0,
            on_default: false,
        };
        let opened = workspace::PullRequest {
            number: 12,
            title: "Fix login".to_owned(),
            state: PullRequestState::Open,
            url: "https://github.com/team/app/pull/12".to_owned(),
        };
        let checkout = Checkout::from(workspace::Checkout {
            files: 3,
            added: 12,
            removed: 4,
            standing: Some(Standing {
                branch: published,
                pull_request: Some(opened),
                on_github: true,
            }),
        });
        assert_eq!(
            serde_json::to_value(checkout).unwrap(),
            json!({
                "added": 12,
                "removed": 4,
                "changes": "3 files",
                "next": {"kind": "push", "says": "2 commits to push"},
                "pull_request": {
                    "says": "#12 Fix login",
                    "stands": "Open",
                    "state": "open",
                    "url": "https://github.com/team/app/pull/12",
                },
            })
        );
        let unread = Checkout::from(workspace::Checkout::default());
        assert_eq!((unread.changes.as_str(), unread.next, unread.pull_request), ("No changes", None, None));
    }
}
