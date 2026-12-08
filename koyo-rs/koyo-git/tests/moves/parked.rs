//! The work coming back to the copy it left parked (`docs/hosts.md` 4.5).

use super::*;

#[test]
fn a_parked_copy_is_brought_forward_with_its_ignored_files_untouched() {
    let hosts = Hosts::new();
    let (buildbox, arrival) = hosts.move_to_buildbox();
    let there = &arrival.path;
    write(&hosts.worktree, "build/out.o", "built while parked\n");
    work_on_buildbox(there);
    let at_buildbox = status(there);
    let back = buildbox.snapshot(there, "m2", &[]).unwrap();
    hosts.send(&buildbox, &hosts.mini, "m2");
    let parked = seen(&hosts.mini).without_index_bytes();
    let (ignored, _) = ignored_and_not(files(&hosts.worktree));

    hosts
        .mini
        .bring_forward(&hosts.worktree, "w1", BRANCH, BRANCH, &back)
        .unwrap();

    assert_eq!(status(&hosts.worktree), at_buildbox);
    assert_eq!(commit(&hosts.worktree, "HEAD"), back.tip);
    let subject = git(&hosts.worktree, &["log", "-1", "--format=%s"]);
    assert_eq!(subject, "at buildbox\n");
    assert_eq!(read(&hosts.worktree, "c1.txt"), "c1\nchanged on buildbox\n");
    assert!(!hosts.worktree.join("tracked.txt").exists());
    let (still_ignored, rest) = ignored_and_not(files(&hosts.worktree));
    assert_eq!(still_ignored, ignored);
    assert_eq!(rest, files(there));

    let brought = Arrival {
        path: hosts.worktree.clone(),
        branch: BRANCH.to_owned(),
        tip: back.tip,
        branch_was: Some(arrival.tip.clone()),
    };
    hosts
        .mini
        .put_back(&hosts.worktree, "w1", BRANCH, &brought)
        .unwrap();
    let put_back = seen(&hosts.mini).without_index_bytes();
    assert!(
        put_back == parked,
        "the copy put back isn't what was parked"
    );
}

#[test]
fn a_changed_parked_copy_is_refused_and_changes_nothing_until_its_changes_are_discarded() {
    let hosts = Hosts::new();
    let (buildbox, arrival) = hosts.move_to_buildbox();
    let back = buildbox.snapshot(&arrival.path, "m2", &[]).unwrap();
    hosts.send(&buildbox, &hosts.mini, "m2");
    append(&hosts.worktree, "tracked.txt", "changed while parked\n");
    write(&hosts.worktree, "stray.txt", "made while parked\n");
    write(&hosts.worktree, "parked.txt", "committed while parked\n");
    git(&hosts.worktree, &["add", "parked.txt"]);
    git(
        &hosts.worktree,
        &["commit", "--quiet", "-m", "parked", "--", "parked.txt"],
    );
    let bring_forward = |copy: &str| {
        hosts
            .mini
            .bring_forward(&hosts.worktree, copy, BRANCH, BRANCH, &back)
    };

    assert!(
        !hosts
            .mini
            .parked_holds(&hosts.worktree, "w1", BRANCH)
            .unwrap()
    );
    let refusal = refused(&[&hosts.mini, &buildbox], || bring_forward("w1"));
    assert_eq!(refusal, Refusal::ParkedChanged);
    let refusal = refused(&[&hosts.mini, &buildbox], || bring_forward("w2"));
    assert_eq!(refusal, Refusal::NotParked, "no copy parked as w2");

    hosts
        .mini
        .discard_parked_changes(&hosts.worktree, "w1", BRANCH)
        .unwrap();
    assert_eq!(status(&hosts.worktree), WORK);
    let (ignored, _) = ignored_and_not(files(&hosts.worktree));
    assert_eq!(ignored.len(), IGNORED.len());
    assert!(
        hosts
            .mini
            .parked_holds(&hosts.worktree, "w1", BRANCH)
            .unwrap()
    );
    bring_forward("w1").unwrap();
    assert_eq!(status(&hosts.worktree), status(&arrival.path));
}
