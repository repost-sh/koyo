//! The registry of terminals (`docs/terminals.md` 13, M1): a terminal outlives its client and is
//! attached again from a snapshot, the registry survives the daemon's restart and starts its
//! programs again, and a worktree's selector scopes what's listed.

use koyo_term_control::{
    AttachMode, ClientError, ClientKind, ErrorCode, EventKind, PROTOCOL, RequestBody,
    ResponseBody, Selector, Status,
};

use super::{ECHOER, StopOnDrop, connect, test_dir, wait_until};

#[test]
fn a_terminal_outlives_its_client_and_reattaches_from_a_snapshot() {
    let dir = test_dir("outlives");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let a = connect(&dir, ClientKind::Cli);
    assert_eq!(a.welcome.protocol, PROTOCOL);
    let (terminal, existed) = a.open("echoer", &cwd, &ECHOER, false);
    assert!(!existed);
    assert_eq!(terminal.name, "echoer");
    let checkout = std::fs::canonicalize(env!("KOYO_CHECKOUT")).unwrap();
    assert_eq!(
        terminal
            .worktree
            .as_ref()
            .map(|worktree| worktree.path.as_path()),
        Some(checkout.as_path())
    );
    assert!(terminal.pid.is_some());
    let handle = terminal.handle;

    let (index, offset) = a.attach(&handle, None);
    let (snapshot_offset, screen) = a.snapshot_text(index);
    assert_eq!(snapshot_offset, offset);
    if !screen.contains("ready") {
        a.output_until(index, "ready");
    }
    a.connection.input(index, b"abc\r").unwrap();
    let (_, reached) = a.output_until(index, "got:abc");
    a.connection.close();
    drop(a);

    let b = connect(&dir, ClientKind::App);
    wait_until("the first client to be forgotten", || {
        b.list().iter().all(|t| t.record.attached_clients == 0)
    });
    let listed = b.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].record.handle, handle);
    assert!(listed[0].record.pid.is_some());
    let (index_b, offset_b) = b.attach(&handle, None);
    assert!(offset_b >= reached);
    let (_, screen) = b.snapshot_text(index_b);
    assert!(screen.contains("ready"), "{screen:?}");
    assert!(screen.contains("got:abc"), "{screen:?}");

    let c = connect(&dir, ClientKind::Cli);
    let (index_c, _) = c.attach(&handle, None);
    c.snapshot_text(index_c);
    b.connection.input(index_b, b"xyz\r").unwrap();
    b.output_until(index_b, "got:xyz");
    c.output_until(index_c, "got:xyz");

    b.connection
        .request(RequestBody::Detach {
            handle: handle.clone(),
        })
        .unwrap();
    let (index_b2, offset_b2) = b.attach(&handle, Some(reached));
    assert_eq!(offset_b2, reached);
    let (replayed, _) = b.output_until(index_b2, "got:xyz");
    assert!(
        !replayed.contains("got:abc"),
        "replay started at {reached}, not from the beginning: {replayed:?}"
    );

    b.connection
        .request(RequestBody::Close {
            handle: handle.clone(),
            force: true,
        })
        .unwrap();
    c.event_until(&handle, |kind| matches!(kind, EventKind::Closed));
    assert!(b.list().is_empty());
    b.connection.request(RequestBody::Shutdown).unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
}

#[test]
fn the_registry_survives_a_restart_and_respawns() {
    let dir = test_dir("restart");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let a = connect(&dir, ClientKind::Cli);
    let (terminal, _) = a.open(
        "sleeper",
        &cwd,
        &["/bin/sh", "-c", "printf 'up\\n'; sleep 30"],
        false,
    );
    let handle = terminal.handle;
    let (index, _) = a.attach(&handle, None);
    if !a.snapshot_text(index).1.contains("up") {
        a.output_until(index, "up");
    }
    a.connection.request(RequestBody::Shutdown).unwrap();
    wait_until("the socket to go", || !dir.socket().exists());

    let b = connect(&dir, ClientKind::Cli);
    let listed = b.list();
    assert_eq!(listed.len(), 1);
    let remembered = &listed[0].record;
    assert_eq!(remembered.handle, handle);
    assert_eq!(remembered.status, Status::Exited);
    assert!(remembered.exit.is_some_and(|exit| exit.daemon_restart));
    assert_eq!(remembered.pid, None);
    let request = RequestBody::Attach {
        handle: handle.clone(),
        size: None,
        mode: AttachMode::Observe,
        since_offset: None,
    };
    let error = b.connection.request(request).unwrap_err();
    assert!(
        matches!(error, ClientError::Protocol(ref e) if e.code == ErrorCode::Exited),
        "{error:?}"
    );

    let read = RequestBody::ReadScreen {
        handle: handle.clone(),
    };
    let ResponseBody::Screen(kept) = b.connection.request(read).unwrap() else {
        panic!("not a screen");
    };
    assert!(
        kept.lines.iter().any(|line| line == "up"),
        "{:?}",
        kept.lines
    );

    let (again, existed) = b.open("sleeper", &cwd, &[], true);
    assert!(existed);
    assert_eq!(again.handle, handle);
    assert_eq!(again.incarnation, 2);
    assert!(again.pid.is_some());
    let (index, _) = b.attach(&handle, None);
    let (_, screen) = b.snapshot_text(index);
    assert!(
        screen.contains("[restored after the terminal daemon restarted]"),
        "{screen}"
    );
    if screen
        .lines()
        .filter(|line| line.trim_end() == "up")
        .count()
        < 2
    {
        b.output_until(index, "up");
    }
    b.connection.request(RequestBody::Shutdown).unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
}

/// A terminal run again runs the program asked, and what it ran when none is asked.
#[test]
fn a_terminal_run_again_runs_the_program_asked_and_what_it_ran_when_none_is() {
    let dir = test_dir("respawn-asked");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let a = connect(&dir, ClientKind::Cli);
    let once = ["/bin/sh", "-c", "printf 'one\\n'"];
    let (terminal, _) = a.open("proc", &cwd, &once, false);
    let handle = terminal.handle;
    wait_until("its program to end", || a.record(&handle).pid.is_none());
    let twice = ["/bin/sh", "-c", "printf 'two\\n'; sleep 30"];
    let (again, existed) = a.open("proc", &cwd, &twice, true);
    assert!(existed);
    assert_eq!(again.command, twice);
    let screen = || a.screen(&handle).lines.join("\n");
    wait_until("the program asked to print", || screen().contains("two"));
    a.connection
        .request(RequestBody::Signal {
            handle: handle.clone(),
            signal: koyo_term_control::Signal::Kill,
        })
        .unwrap();
    wait_until("it to end again", || a.record(&handle).pid.is_none());
    let (third, _) = a.open("proc", &cwd, &[], true);
    assert_eq!(third.command, twice, "none asked: what it ran");
}

/// A terminal run again after the daemon restarted is said to every client as opened, as it was
/// opened first.
#[test]
fn a_terminal_run_again_after_the_daemon_restarted_is_said_opened() {
    let dir = test_dir("respawn-said");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let a = connect(&dir, ClientKind::Cli);
    let (terminal, _) = a.open("sleeper", &cwd, &["/bin/sh", "-c", "sleep 30"], false);
    a.connection.request(RequestBody::Shutdown).unwrap();
    wait_until("the socket to go", || !dir.socket().exists());

    let b = connect(&dir, ClientKind::Cli);
    let watching = connect(&dir, ClientKind::App);
    b.open("sleeper", &cwd, &[], true);
    let opened = watching.event_until(&terminal.handle, |kind| {
        matches!(kind, EventKind::Opened { .. })
    });
    let EventKind::Opened { terminal: again } = opened else {
        panic!("{opened:?}");
    };
    assert_eq!(again.incarnation, 2);
    b.connection.request(RequestBody::Shutdown).unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
}

#[test]
fn worktree_selectors_scope_the_list() {
    let dir = test_dir("scoped");
    let _stop = StopOnDrop(dir.clone());
    let root = dir.root().parent().unwrap().to_path_buf();
    let main = root.join("repo");
    let feat = root.join("repo-feat");
    std::fs::create_dir_all(main.join(".git/worktrees/feat")).unwrap();
    std::fs::create_dir_all(&feat).unwrap();
    std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(
        main.join(".git/worktrees/feat/HEAD"),
        "ref: refs/heads/feat-x\n",
    )
    .unwrap();
    std::fs::write(
        main.join(".git/worktrees/feat/gitdir"),
        format!("{}/.git\n", feat.display()),
    )
    .unwrap();
    std::fs::write(
        feat.join(".git"),
        format!("gitdir: {}/.git/worktrees/feat\n", main.display()),
    )
    .unwrap();

    let a = connect(&dir, ClientKind::Cli);
    let (in_main, _) = a.open("shell", &main, &["/bin/sh", "-c", "sleep 30"], false);
    let (in_feat, _) = a.open("shell", &feat, &["/bin/sh", "-c", "sleep 30"], false);
    assert_ne!(
        in_main.handle, in_feat.handle,
        "the same name in two worktrees is two terminals"
    );
    assert_eq!(
        in_main.worktree.as_ref().unwrap().branch.as_deref(),
        Some("main")
    );
    assert_eq!(
        in_feat.worktree.as_ref().unwrap().branch.as_deref(),
        Some("feat-x")
    );
    assert_eq!(
        in_feat.worktree.as_ref().unwrap().repo_main,
        in_main.worktree.as_ref().unwrap().path
    );

    let request = RequestBody::ListTerminals {
        worktree: Some(Selector::Branch("feat-x".into())),
        status: None,
    };
    let ResponseBody::Terminals { terminals } = a.connection.request(request).unwrap() else {
        panic!()
    };
    assert_eq!(terminals.len(), 1);
    assert_eq!(terminals[0].record.handle, in_feat.handle);
    assert_eq!(a.list().len(), 2);

    let (same, existed) = a.open("shell", &feat, &[], false);
    assert!(existed);
    assert_eq!(same.handle, in_feat.handle);
    a.connection.request(RequestBody::Shutdown).unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
}
