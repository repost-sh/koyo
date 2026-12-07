use std::path::PathBuf;

use koyo_workspace_control::{Worktree, WorktreeId};

use crate::{Host, git};

/// Each checkout's folder and id, in the order listed.
fn ids(worktrees: &[Worktree]) -> Vec<(PathBuf, WorktreeId)> {
    (worktrees.iter())
        .map(|worktree| (worktree.path.clone(), worktree.id.clone()))
        .collect()
}

#[test]
fn a_checkout_keeps_the_id_it_was_first_listed_with_until_git_lists_it_no_more() {
    let host = Host::new();
    let app = host.repo("app");
    let side = host.root.join("side");
    let side_arg = side.to_str().unwrap();
    git(&app, &["worktree", "add", "-b", "side", side_arg]);
    let first = ids(&host.client.add_project(&app).unwrap().worktrees);
    assert_eq!(first.len(), 2, "the main checkout has one too");
    assert_ne!(first[0].1, first[1].1);
    let other = host.client();
    assert_eq!(ids(&other.worktrees(&app).unwrap().worktrees), first);
    host.restart();
    assert_eq!(ids(&host.client.worktrees(&app).unwrap().worktrees), first);

    let third = host.root.join("third");
    git(
        &app,
        &["worktree", "add", "-b", "third", third.to_str().unwrap()],
    );
    let listing: Vec<_> = (0..4)
        .map(|_| {
            let client = host.client();
            let app = app.clone();
            std::thread::spawn(move || ids(&client.worktrees(&app).unwrap().worktrees))
        })
        .collect();
    let listed: Vec<_> = listing
        .into_iter()
        .map(|each| each.join().unwrap())
        .collect();
    assert!(
        listed.iter().all(|each| *each == listed[0]),
        "one id for one checkout: {listed:?}"
    );
    assert_eq!(listed[0][..2], first[..]);

    git(&app, &["worktree", "remove", side_arg]);
    assert_eq!(host.client.worktrees(&app).unwrap().worktrees.len(), 2);
    git(&app, &["worktree", "add", side_arg, "side"]);
    let again = ids(&host.client.worktrees(&app).unwrap().worktrees);
    assert_eq!((&again[0], &again[2]), (&first[0], &listed[0][2]));
    assert_eq!(again[1].0, side);
    assert_ne!(again[1].1, first[1].1, "made again, a checkout of its own");
}
