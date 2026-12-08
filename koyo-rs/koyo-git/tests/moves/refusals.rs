//! What stops a move (`docs/hosts.md` 4.6), each refusal changing nothing, and a first arrival
//! undone.

use koyo_git::Operation;

use super::*;

#[test]
fn a_merge_under_way_submodules_and_lfs_files_are_refused_and_change_nothing() {
    let merging = Hosts::new();
    let app = merging.mini.path();
    git(app, &["switch", "--quiet", "-c", "other"]);
    commit_file(app, "tracked.txt", "theirs\n");
    git(app, &["switch", "--quiet", "main"]);
    commit_file(app, "tracked.txt", "ours\n");
    git_stopping(app, &["merge", "other"]);
    let buildbox = merging.buildbox();
    let refusal = refused(&[&merging.mini, &buildbox], || {
        merging.mini.snapshot(app, "m1", &[])
    });
    assert_eq!(refusal, Refusal::UnderWay(Operation::Merge));
    let read_only = refused(&[&merging.mini], || {
        merging.mini.refusal(app)?.map_or(Ok(()), |refusal| Err(MoveError::Refused(refusal)))
    });
    assert_eq!(read_only, refusal);

    let with_submodule = Hosts::new();
    let app = with_submodule.mini.path();
    std::fs::create_dir(app.join("lib")).unwrap();
    let gitlink = format!("160000,{},lib", commit(app, "HEAD"));
    git(app, &["update-index", "--add", "--cacheinfo", &gitlink]);
    git(app, &["commit", "--quiet", "-m", "lib"]);
    let buildbox = with_submodule.buildbox();
    let refusal = refused(&[&with_submodule.mini, &buildbox], || {
        with_submodule.mini.snapshot(app, "m1", &[])
    });
    assert_eq!(refusal, Refusal::Submodules);

    let with_lfs = Hosts::new();
    let app = with_lfs.mini.path();
    commit_file(
        app,
        ".gitattributes",
        "*.bin filter=lfs diff=lfs merge=lfs -text\n",
    );
    commit_file(app, "asset.bin", "large\n");
    let buildbox = with_lfs.buildbox();
    let refusal = refused(&[&with_lfs.mini, &buildbox], || {
        with_lfs.mini.snapshot(app, "m1", &[])
    });
    assert_eq!(refusal, Refusal::LfsFiles);

    let with_repository = Hosts::new();
    let nested = with_repository.worktree.join("vendor/lib");
    std::fs::create_dir_all(&nested).unwrap();
    git(&nested, &["init", "--quiet"]);
    git(&nested, &["commit", "--quiet", "--allow-empty", "-m", "lib"]);
    let refusal = refused(&[&with_repository.mini], || {
        let worktree = &with_repository.worktree;
        let read_only = with_repository.mini.refusal(worktree).unwrap();
        assert_eq!(read_only, Some(Refusal::Submodules));
        with_repository.mini.snapshot(worktree, "m1", &[])
    });
    assert_eq!(refusal, Refusal::Submodules, "a repository not yet staged");
}

#[test]
fn a_branch_ahead_or_open_at_the_destination_is_refused_and_changes_nothing() {
    let hosts = Hosts::new();
    let buildbox = hosts.buildbox();
    let snapshot = hosts.mini.snapshot(&hosts.worktree, "m1", &[]).unwrap();
    hosts.send(&hosts.mini, &buildbox, "m1");
    let there = buildbox.path();
    let tip_tree = format!("{}^{{tree}}", snapshot.tip);
    let only_there = [
        "commit-tree",
        &tip_tree,
        "-p",
        &snapshot.tip,
        "-m",
        "only here",
    ];
    let ahead = git(there, &only_there);
    git(there, &["update-ref", "refs/heads/fix-login", ahead.trim()]);
    let arrive = || buildbox.arrive(&snapshot, BRANCH, &hosts.arriving());
    let refusal = refused(&[&hosts.mini, &buildbox], arrive);
    assert_eq!(refusal, Refusal::BranchAhead);
    assert!(!hosts.mini.contains(&snapshot.tip, ahead.trim()).unwrap());
    assert!(hosts.mini.contains(&snapshot.tip, &format!("{}^", snapshot.tip)).unwrap());

    let behind = commit(there, &format!("{}^", snapshot.tip));
    git(there, &["update-ref", "refs/heads/fix-login", &behind]);
    let other = hosts.root.0.join("buildbox/worktrees/app/other");
    git(
        there,
        &[
            "worktree",
            "add",
            "--quiet",
            other.to_str().unwrap(),
            BRANCH,
        ],
    );
    let refusal = refused(&[&hosts.mini, &buildbox], arrive);
    assert_eq!(refusal, Refusal::BranchOpen);
}

#[test]
fn undoing_an_arrival_takes_its_worktree_away_and_puts_its_branch_back() {
    let hosts = Hosts::new();
    let buildbox = hosts.buildbox();
    let snapshot = hosts.mini.snapshot(&hosts.worktree, "m1", &[]).unwrap();
    hosts.send(&hosts.mini, &buildbox, "m1");
    let there = buildbox.path();
    let behind = commit(there, &format!("{}^", snapshot.tip));
    git(there, &["update-ref", "refs/heads/fix-login", &behind]);

    for was in [Some(behind), None] {
        if was.is_none() {
            git(there, &["update-ref", "-d", "refs/heads/fix-login"]);
        }
        let before = seen(&buildbox);
        let arrival = buildbox
            .arrive(&snapshot, BRANCH, &hosts.arriving())
            .unwrap();
        assert_eq!(arrival.branch_was, was);
        assert_eq!(commit(there, "refs/heads/fix-login"), snapshot.tip);
        buildbox.undo_arrival(&arrival).unwrap();
        buildbox.undo_arrival(&arrival).unwrap();
        assert!(
            seen(&buildbox) == before,
            "the undone arrival left something behind"
        );
        assert!(!hosts.arriving().exists());
    }
}

/// Commits `file` in `dir`, holding `text`.
fn commit_file(dir: &Path, file: &str, text: &str) {
    write(dir, file, text);
    git(dir, &["add", file]);
    git(dir, &["commit", "--quiet", "-m", file]);
}

/// Runs git in `dir` for a step that stops part way, as a merge with conflicts does.
fn git_stopping(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(!output.status.success(), "git {args:?} didn't stop");
}
