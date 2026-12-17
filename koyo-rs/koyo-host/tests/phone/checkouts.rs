//! A worktree's checkout as the phone follows it through its host's own workspace service: what's
//! changed as it's written, how its branch stands once it's pushed and committed on, none while the
//! host can't be reached, and back with it.

use std::fs;

use koyo_gateway_control::DeviceId;
use koyo_phone::{Checkout, NextKind, Request, Update};
use koyo_workspace_control::WorktreeId;

use super::host::git;
use super::layouts::main_checkout;
use super::{TestPhone, started};

/// The next state of the checkout of `worktree` on `host` the phone hands on where `holds` holds.
fn checkout_where(
    phone: &TestPhone,
    (host, worktree): (DeviceId, &WorktreeId),
    what: &str,
    holds: impl Fn(Option<&Checkout>) -> bool,
) -> Option<Checkout> {
    phone.until(what, |update| match update {
        Update::Checkout {
            host: of,
            worktree: which,
            checkout,
        } if *of == host && which == worktree && holds(checkout.as_ref()) => Some(checkout.clone()),
        _ => None,
    })
}

#[test]
fn the_phone_follows_what_a_checkout_changed_and_how_its_branch_stands() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let (project, worktree) = main_checkout(&phone, &alpha, host);
    let followed = (host, &worktree);
    let asked = Request::Checkout {
        host,
        worktree: worktree.clone(),
    };
    phone.phone().request(asked).unwrap();
    let first = checkout_where(&phone, followed, "the checkout", |checkout| checkout.is_some());
    assert_eq!(first.unwrap().changes, "No changes");

    fs::write(project.join("new.txt"), "one\ntwo\n").unwrap();
    let changed = checkout_where(&phone, followed, "the new file", |checkout| {
        checkout.is_some_and(|checkout| checkout.changes == "1 file")
    });
    let changed = changed.unwrap();
    assert_eq!((changed.added, changed.removed), (2, 0));
    assert_eq!(changed.next, None, "there's no remote to publish to");

    let origin = alpha.root().join("origin.git");
    git(alpha.root(), &["init", "--bare", "-q", origin.to_str().unwrap()]).unwrap();
    git(&project, &["remote", "add", "origin", origin.to_str().unwrap()]).unwrap();
    git(&project, &["push", "-q", "--set-upstream", "origin", "HEAD"]).unwrap();
    git(&project, &["add", "--all"]).unwrap();
    git(&project, &["commit", "-q", "-m", "new"]).unwrap();
    let to_push = |checkout: Option<&Checkout>| {
        let next = checkout.and_then(|checkout| checkout.next.as_ref());
        next.is_some_and(|next| next.kind == NextKind::Push && next.says == "1 commit to push")
    };
    checkout_where(&phone, followed, "a commit to push", to_push);

    let port = alpha.port().unwrap();
    alpha.stop_gateway().unwrap();
    checkout_where(&phone, followed, "no checkout", |checkout| checkout.is_none());
    alpha.start_gateway(port).unwrap();
    checkout_where(&phone, followed, "the checkout back", to_push);
}
