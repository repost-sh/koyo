//! A snapshot sent through the pipe, arriving for the first time.

use super::*;

#[test]
fn a_snapshot_arrives_with_the_same_status_and_without_its_ignored_files() {
    let hosts = Hosts::new();
    let mini = seen(&hosts.mini);
    let snapshot = hosts.mini.snapshot(&hosts.worktree, "m1").unwrap();
    let mut kept = seen(&hosts.mini);
    kept.refs = mini.refs.clone();
    assert!(kept == mini, "the snapshot changed more than refs at mini");

    let buildbox = hosts.buildbox();
    assert_eq!(buildbox.remote_url().unwrap().as_deref(), Some(ORIGIN));
    hosts.send(&hosts.mini, &buildbox, "m1");
    let arrival = buildbox
        .arrive(&snapshot, BRANCH, &hosts.arriving())
        .unwrap();

    assert_eq!(status(&arrival.path), WORK);
    let head = git(&arrival.path, &["symbolic-ref", "HEAD"]);
    assert_eq!(head.trim(), format!("refs/heads/{BRANCH}"));
    assert_eq!(commit(&arrival.path, "HEAD"), snapshot.tip);
    let (ignored, rest) = ignored_and_not(files(&hosts.worktree));
    assert_eq!(ignored.len(), IGNORED.len());
    assert_eq!(files(&arrival.path), rest);
}

#[test]
fn a_send_carries_only_the_objects_the_destination_lacks() {
    let hosts = Hosts::new();
    let folder = hosts.root.0.join("buildbox/repos/app.git");
    let (app, folder) = (
        hosts.mini.path().to_str().unwrap(),
        folder.to_str().unwrap(),
    );
    let single = ["--single-branch", "--branch", "main"];
    git(
        &hosts.root.0,
        &[&["clone", "--quiet", "--bare"][..], &single, &[app, folder]].concat(),
    );
    let buildbox = Repo::open(Path::new(folder)).unwrap();
    let snapshot = hosts.mini.snapshot(&hosts.worktree, "m1").unwrap();

    let sent = hosts.send(&hosts.mini, &buildbox, "m1");

    assert!(
        sent.starts_with(b"000eversion 2\n"),
        "mini didn't speak protocol 2"
    );
    let staged = snapshot.staged.as_deref().unwrap();
    let wanted = [&snapshot.work, staged, "--not", "main"];
    let lacked = git(
        hosts.mini.path(),
        &[&["rev-list", "--objects"][..], &wanted].concat(),
    );
    assert_eq!(
        usize::try_from(objects_sent(&sent)).unwrap(),
        lacked.lines().count()
    );
    let arrived = git(
        buildbox.path(),
        &["for-each-ref", "--format=%(objectname) %(refname)"],
    );
    let moved = format!(
        "{staged} refs/koyo/moves/m1/staged\n{} refs/koyo/moves/m1/work\n",
        snapshot.work
    );
    assert!(arrived.ends_with(&moved), "{arrived}");
}

#[test]
fn the_ticked_ignored_files_arrive_in_the_same_fetch_and_never_over_a_file_that_is_there() {
    let hosts = Hosts::new();
    write(&hosts.worktree, "config/.env", "local\n");
    let buildbox = hosts.buildbox();
    let snapshot = hosts.mini.snapshot(&hosts.worktree, "m1").unwrap();
    let ticked = [".env", "config/.env"].map(str::to_owned);
    hosts.mini.carry(&hosts.worktree, "m1", &ticked).unwrap();
    hosts.send(&hosts.mini, &buildbox, "m1");
    let arrival = buildbox
        .arrive(&snapshot, BRANCH, &hosts.arriving())
        .unwrap();
    write(&arrival.path, "config/.env", "already here\n");

    buildbox.write_carried(&arrival.path, "m1").unwrap();

    assert_eq!(read(&arrival.path, ".env"), "ignored .env\n");
    assert_eq!(read(&arrival.path, "config/.env"), "already here\n");
    assert!(!arrival.path.join("build/out.o").exists());
    assert!(!arrival.path.join("node_modules/dep.js").exists());
    assert_eq!(status(&arrival.path), WORK);
}
