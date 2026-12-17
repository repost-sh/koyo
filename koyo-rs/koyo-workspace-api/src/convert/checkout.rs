//! A worktree's checkout as it's followed, in the schema's messages and back.

use koyo_proto::workspace::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use super::known;
use crate::checkout::{Branch, Checkout, CheckoutNow, PullRequest, PullRequestState, Standing};

impl From<CheckoutNow> for pb::FollowCheckoutResponse {
    fn from(CheckoutNow(checkout): CheckoutNow) -> Self {
        pb::FollowCheckoutResponse {
            checkout: checkout.map(Into::into),
        }
    }
}

impl TryFrom<pb::FollowCheckoutResponse> for CheckoutNow {
    type Error = Invalid;

    fn try_from(said: pb::FollowCheckoutResponse) -> Result<Self, Invalid> {
        let checkout = said.checkout.map(TryInto::try_into).transpose()?;
        Ok(CheckoutNow(checkout))
    }
}

impl From<Checkout> for pb::Checkout {
    fn from(checkout: Checkout) -> Self {
        pb::Checkout {
            files: checkout.files,
            added: checkout.added,
            removed: checkout.removed,
            standing: checkout.standing.map(Into::into),
        }
    }
}

impl TryFrom<pb::Checkout> for Checkout {
    type Error = Invalid;

    fn try_from(checkout: pb::Checkout) -> Result<Self, Invalid> {
        Ok(Checkout {
            files: checkout.files,
            added: checkout.added,
            removed: checkout.removed,
            standing: checkout.standing.map(TryInto::try_into).transpose()?,
        })
    }
}

impl From<Standing> for pb::Standing {
    fn from(standing: Standing) -> Self {
        pb::Standing {
            branch: Some(standing.branch.into()),
            on_github: standing.on_github,
            pull_request: standing.pull_request.map(Into::into),
        }
    }
}

impl TryFrom<pb::Standing> for Standing {
    type Error = Invalid;

    fn try_from(standing: pb::Standing) -> Result<Self, Invalid> {
        Ok(Standing {
            branch: required(standing.branch, "the branch")?.into(),
            pull_request: standing.pull_request.map(TryInto::try_into).transpose()?,
            on_github: standing.on_github,
        })
    }
}

impl From<Branch> for pb::Branch {
    fn from(branch: Branch) -> Self {
        pb::Branch {
            remote: branch.remote,
            published: branch.published,
            ahead: branch.ahead,
            behind: branch.behind,
            on_default: branch.on_default,
        }
    }
}

impl From<pb::Branch> for Branch {
    fn from(branch: pb::Branch) -> Self {
        Branch {
            remote: branch.remote,
            published: branch.published,
            ahead: branch.ahead,
            behind: branch.behind,
            on_default: branch.on_default,
        }
    }
}

impl From<PullRequest> for pb::PullRequest {
    fn from(pull: PullRequest) -> Self {
        let state = match pull.state {
            PullRequestState::Draft => pb::pull_request::State::Draft,
            PullRequestState::Open => pb::pull_request::State::Open,
            PullRequestState::Merged => pb::pull_request::State::Merged,
            PullRequestState::Closed => pb::pull_request::State::Closed,
        };
        pb::PullRequest {
            number: pull.number,
            title: pull.title,
            state: state.into(),
            url: pull.url,
        }
    }
}

impl TryFrom<pb::PullRequest> for PullRequest {
    type Error = Invalid;

    fn try_from(pull: pb::PullRequest) -> Result<Self, Invalid> {
        let state = known(pull.state, "a pull request's state", |number| {
            match pb::pull_request::State::try_from(number).ok()? {
                pb::pull_request::State::Draft => Some(PullRequestState::Draft),
                pb::pull_request::State::Open => Some(PullRequestState::Open),
                pb::pull_request::State::Merged => Some(PullRequestState::Merged),
                pb::pull_request::State::Closed => Some(PullRequestState::Closed),
                pb::pull_request::State::Unspecified => None,
            }
        })?;
        Ok(PullRequest {
            number: pull.number,
            title: pull.title,
            state,
            url: pull.url,
        })
    }
}
