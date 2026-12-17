//! A worktree's checkout as its followers hear it: its changes, then how its branch stands, each
//! again as it changes, until it's gone. No GitHub answers here, so no pull request is said.

use crossbeam_channel::RecvTimeoutError;
use koyo_workspace_control::{Branch, Checkout, Code, Next, Standing, WorktreeId};

use crate::{Host, WAIT, commit, failure, git, until};

/// Whether a checkout has `files` changed, with the lines `added` and `removed`.
fn changed(checkout: Option<&Checkout>, files: u32, (added, removed): (u32, u32)) -> bool {
    checkout.is_some_and(|checkout| {
        (checkout.files, checkout.added, checkout.removed) == (files, added, removed)
    })
}

/// Whether how a checkout's branch stands is read, and `wanted` is what can be done next with it.
fn needs(checkout: Option<&Checkout>, wanted: Next) -> bool {
    let standing = checkout.and_then(|checkout| checkout.standing.as_ref());
    standing.and_then(Standing::next) == Some(wanted)
}

#[test]
fn followers_hear_a_checkouts_changes_and_how_its_branch_stands_as_they_change() {
    let host = Host::new();
    let app = host.clone("app");
    let added = host.client().add_project(&app).unwrap();
    let path = host.root.join("side");
    git(&app, &["worktree", "add", "-b", "side", path.to_str().unwrap()]);
    let listed = host.client().worktrees(&app).unwrap().worktrees;
    let side = listed.into_iter().find(|listed| listed.path == path).unwrap();
    let client = host.client();
    let (states, following) = client.follow_checkout(&app, &side.id).unwrap();
    let first = states.recv_timeout(WAIT).unwrap();
    assert!(changed(first.as_ref(), 0, (0, 0)), "{first:?}");

    std::fs::write(side.path.join("README.md"), "one\ntwo\n").unwrap();
    std::fs::write(side.path.join("new.txt"), "new\n").unwrap();
    until(&states, |checkout| {
        changed(checkout.as_ref(), 2, (3, 1)) && needs(checkout.as_ref(), Next::Publish)
    });

    let other = host.another();
    let (joined, _other_following) = other.follow_checkout(&app, &side.id).unwrap();
    let last = joined.recv_timeout(WAIT).unwrap();
    assert!(changed(last.as_ref(), 2, (3, 1)), "one joining hears the last state: {last:?}");

    git(&side.path, &["push", "--set-upstream", "origin", "HEAD"]);
    git(&side.path, &["add", "--all"]);
    git(&side.path, &["commit", "-m", "both"]);
    for states in [&states, &joined] {
        until(states, |checkout| {
            changed(checkout.as_ref(), 0, (0, 0)) && needs(checkout.as_ref(), Next::Push(1))
        });
    }

    drop(following);
    let ended = states.recv_timeout(WAIT);
    assert_eq!(ended.map(drop), Err(RecvTimeoutError::Disconnected), "let go, it hears no more");
    let loss = host.client().inspect_worktree(&app, &side.id).unwrap().loss;
    host.client().remove_worktree(&app, &side.id, loss, false).unwrap();
    until(&joined, Option::is_none);

    let main = &added.worktrees[0];
    let (states, _following) = host.client().follow_checkout(&app, &main.id).unwrap();
    commit(&app, "more.txt", "more\n");
    let standing = until(&states, |checkout| needs(checkout.as_ref(), Next::Push(1)));
    let branch = Branch {
        remote: true,
        published: true,
        ahead: 1,
        behind: 0,
        on_default: true,
    };
    let stands = Standing {
        branch,
        ..Standing::default()
    };
    assert_eq!(standing.and_then(|checkout| checkout.standing), Some(stands));
    host.client().remove_project(&app).unwrap();
    while states.recv_timeout(WAIT).is_ok() {}
    assert_eq!(states.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
}

#[test]
fn a_worktree_the_host_doesnt_list_isnt_followed() {
    let host = Host::new();
    let app = host.repo("app");
    host.client().add_project(&app).unwrap();
    let unknown = WorktreeId("nowhere".into());
    let refused = host.client().follow_checkout(&app, &unknown).unwrap_err();
    assert_eq!(failure(refused), Code::NotFound);
}
