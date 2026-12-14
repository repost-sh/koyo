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
fn a_checkout_keeps_the_id_it_was_first_listed_with_wherever_git_moves_it_until_it_is_removed() {
    let host = Host::new();
    let app = host.repo("app");
    let side = host.root.join("side");
    let side_arg = side.to_str().unwrap();
    git(&app, &["worktree", "add", "-b", "side", side_arg]);
    let first = ids(&host.client().add_project(&app).unwrap().worktrees);
    assert_eq!(first.len(), 2, "the main checkout has one too");
    assert_ne!(first[0].1, first[1].1);
    let other = host.another();
    assert_eq!(ids(&other.worktrees(&app).unwrap().worktrees), first);
    host.restart();
    assert_eq!(ids(&host.client().worktrees(&app).unwrap().worktrees), first);

    let third = host.root.join("third");
    git(
        &app,
        &["worktree", "add", "-b", "third", third.to_str().unwrap()],
    );
    let listing: Vec<_> = (0..4)
        .map(|_| {
            let client = host.another();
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

    let moved = host.root.join("moved");
    git(
        &app,
        &[
            "worktree",
            "move",
            third.to_str().unwrap(),
            moved.to_str().unwrap(),
        ],
    );
    let after_move = ids(&host.client().worktrees(&app).unwrap().worktrees);
    let moved = (moved, listed[0][2].1.clone());
    assert_eq!(
        after_move,
        [first[0].clone(), moved.clone(), first[1].clone()],
        "moved, the same id"
    );

    git(&app, &["worktree", "remove", side_arg]);
    git(&app, &["worktree", "add", side_arg, "side"]);
    let again = ids(&host.client().worktrees(&app).unwrap().worktrees);
    assert_eq!((&again[0], &again[1]), (&first[0], &moved));
    assert_eq!(again[2].0, side);
    assert_ne!(
        again[2].1, first[1].1,
        "removed and made again, between two listings: a checkout of its own"
    );
}
