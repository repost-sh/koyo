//! A worktree's checkout as a follow of it hears it.

use koyo_proto::workspace::v1 as pb;
use serde_json::json;

use super::{as_json, on_the_wire};
use crate::checkout::{Branch, Checkout, CheckoutNow, PullRequest, PullRequestState, Standing};

#[test]
fn a_checkout_is_none_then_its_changes_then_how_its_branch_stands() {
    on_the_wire::<_, pb::FollowCheckoutResponse>(&CheckoutNow(None));
    let read = Checkout {
        files: 3,
        added: 12,
        removed: 4,
        standing: None,
    };
    on_the_wire::<_, pb::FollowCheckoutResponse>(&CheckoutNow(Some(read.clone())));
    let pull_request = PullRequest {
        number: 12,
        title: "Fix login".to_owned(),
        state: PullRequestState::Open,
        url: "https://github.com/team/app/pull/12".to_owned(),
    };
    as_json(
        &pull_request,
        &json!({
            "number": 12,
            "title": "Fix login",
            "state": "open",
            "url": "https://github.com/team/app/pull/12",
        }),
    );
    let standing = Standing {
        branch: Branch {
            remote: true,
            published: true,
            ahead: 2,
            behind: 1,
            on_default: false,
        },
        pull_request: Some(pull_request),
        on_github: true,
    };
    let stood = Checkout {
        standing: Some(standing),
        ..read
    };
    on_the_wire::<_, pb::FollowCheckoutResponse>(&CheckoutNow(Some(stood)));
}
