use std::path::Path;

use koyo_workspace_control::{Head, Listing};

use crate::{Host, WAIT, git, until};

fn has(listing: &Listing, path: &Path, branch: &str) -> bool {
    listing
        .worktrees
        .iter()
        .any(|worktree| worktree.path == path && worktree.head == Head::Branch(branch.into()))
}

#[test]
fn followers_are_sent_the_list_when_a_worktree_is_added_or_a_checkout_switches() {
    let host = Host::new();
    let app = host.repo("app");
    host.client().add_project(&app).unwrap();
    let (listings, _following) = host.client().follow_worktrees(&app).unwrap();
    let listing = listings.recv_timeout(WAIT).unwrap();
    assert_eq!(listing.worktrees.len(), 1);
    assert!(has(&listing, &app, "main"));
    let other = host.another();
    let (other_listings, _other_following) = other.follow_worktrees(&app).unwrap();

    let side = host.root.join("side");
    git(
        &app,
        &["worktree", "add", "-b", "side", side.to_str().unwrap()],
    );
    let added = until(&listings, |listing| has(listing, &side, "side"));
    assert_eq!(added.worktrees.len(), 2);
    until(&other_listings, |listing| has(listing, &side, "side"));

    git(&app, &["switch", "-c", "next"]);
    until(&listings, |listing| has(listing, &app, "next"));
    git(&side, &["switch", "-c", "elsewhere"]);
    let switched = until(&listings, |listing| has(listing, &side, "elsewhere"));
    assert!(has(&switched, &app, "next"));

    host.restart();
}
