use std::path::Path;

use koyo_workspace_control::{Followed, Head};

use crate::{Host, git, until};

fn has(followed: &Followed, path: &Path, branch: &str) -> bool {
    followed
        .worktrees
        .iter()
        .any(|worktree| worktree.path == path && worktree.head == Head::Branch(branch.into()))
}

#[test]
fn followers_are_sent_the_list_when_a_worktree_is_added_or_a_checkout_switches() {
    let host = Host::new();
    let app = host.repo("app");
    host.client.add_project(&app).unwrap();
    let notices = host.client.subscribe();
    let listing = host.client.follow(&app).unwrap();
    assert_eq!(listing.worktrees.len(), 1);
    assert!(has(
        &Followed {
            project: app.clone(),
            worktrees: listing.worktrees,
            user: None,
        },
        &app,
        "main"
    ));
    let other = host.client();
    let other_notices = other.subscribe();
    other.follow(&app).unwrap();

    let side = host.root.join("side");
    git(
        &app,
        &["worktree", "add", "-b", "side", side.to_str().unwrap()],
    );
    let added = until(&notices, |followed| has(followed, &side, "side"));
    assert_eq!(added.project, app);
    assert_eq!(added.worktrees.len(), 2);
    until(&other_notices, |followed| has(followed, &side, "side"));

    git(&app, &["switch", "-c", "next"]);
    until(&notices, |followed| has(followed, &app, "next"));
    git(&side, &["switch", "-c", "elsewhere"]);
    let switched = until(&notices, |followed| has(followed, &side, "elsewhere"));
    assert!(has(&switched, &app, "next"));

    host.restart();
}
