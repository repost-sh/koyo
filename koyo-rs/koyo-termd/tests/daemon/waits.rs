//! What the daemon does of its own accord for its clients: it answers a wait itself as the
//! terminal changes, and from what the terminal left across its close; it closes a terminal once
//! its program ended as long ago as whoever opened it chose, and keeps one opened to stay; and it
//! says every event of a terminal in order, the first that it opened, each a version past the last.

use std::path::Path;
use std::time::Duration;

use koyo_term_control::catalog::args::WaitFor;
use koyo_term_control::{
    ClientKind, CloseAfterExit, EventKind, Handle, OpenRequest, Place, Program, Selector, Size,
    Status, WaitRequest,
};

use super::{Client, StopOnDrop, connect, test_dir, wait_until};

fn wait(handle: &Handle, until: WaitFor, pattern: Option<&str>, timeout_ms: u64) -> WaitRequest {
    WaitRequest {
        handle: handle.clone(),
        until,
        pattern: pattern.map(str::to_owned),
        stable: Duration::from_millis(500),
        timeout: Duration::from_millis(timeout_ms),
        after_input: None,
    }
}

/// `program` through sh, in the checkout, closed `close_after_exit` once it ends.
fn opened(client: &Client, program: &str, close_after_exit: CloseAfterExit) -> Handle {
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(Path::new(env!("KOYO_TARGET_DIR")).to_path_buf()),
    };
    let program = Program::argv(vec!["/bin/sh".into(), "-c".into(), program.into()]);
    let request = OpenRequest {
        size: Some(Size::cells(60, 12)),
        close_after_exit,
        ..OpenRequest::new(place, program)
    };
    client.opened(&request).handle
}

#[test]
fn the_daemon_answers_a_wait_as_the_terminal_changes_and_from_what_it_left_once_closed() {
    let dir = test_dir("daemon-waits");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::App);
    let handle = opened(&app, "sleep 0.3; echo ready-$((40+2)); exec sleep 600", CloseAfterExit::Never);

    let found = app.connection.wait(&wait(&handle, WaitFor::Text, Some("ready-4\\d"), 10_000)).unwrap();
    assert!(found.met, "{found:?}");
    let at = found.found.as_ref().map(|found| (found.col, found.text.as_str()));
    assert_eq!(at, Some((0, "ready-42")), "{found:?}");

    let unmet = app.connection.wait(&wait(&handle, WaitFor::Exited, None, 300)).unwrap();
    assert!(!unmet.met && unmet.elapsed_ms >= 300, "{unmet:?}");
    assert_eq!((unmet.record.status, unmet.closed_ms), (Status::Running, None));

    let across = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| app.connection.wait(&wait(&handle, WaitFor::Exited, None, 20_000)));
        app.connection.close_terminal(&handle).unwrap();
        waiting.join().unwrap()
    })
    .unwrap();
    assert!(across.met, "{across:?}");
    assert!(across.closed_ms.is_some() && across.elapsed_ms < 20_000, "{across:?}");
    assert_eq!(across.record.exit.and_then(|exit| exit.signal), Some(1), "hung up as it closed");

    let after = app.connection.wait(&wait(&handle, WaitFor::Gone, Some("ready"), 20_000)).unwrap();
    assert!(!after.met && after.elapsed_ms < 20_000, "the closed screen still shows it: {after:?}");
    assert_eq!(after.closed_ms, across.closed_ms);
}

/// A terminal the person opened to go once its program ended a while is closed by the daemon
/// then, as any close leaves it read a while yet; one an agent opened, which stays until it's
/// closed, stays, though its program ended first. One whose program ended before the daemon
/// stopped goes as its time comes in the daemon started next, which has no thread for it.
#[test]
fn a_terminal_goes_once_its_program_ended_as_long_ago_as_whoever_opened_it_chose() {
    let dir = test_dir("close-after-exit");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::App);
    let relay = connect(&dir, ClientKind::Relay);
    let agents = opened(&relay, "exit 0", CloseAfterExit::Never);
    app.event_until(&agents, |kind| matches!(kind, EventKind::Exited { .. }));
    let persons = opened(&app, "exit 0", CloseAfterExit::After(Duration::from_millis(200)));
    app.event_until(&persons, |kind| matches!(kind, EventKind::Exited { .. }));
    app.event_until(&persons, |kind| matches!(kind, EventKind::Closed));
    let listed: Vec<Handle> = (app.list().into_iter()).map(|summary| summary.record.handle).collect();
    assert_eq!(listed, std::slice::from_ref(&agents), "the agent's stays, ended");
    let waited = app.connection.wait(&wait(&persons, WaitFor::Exited, None, 1000)).unwrap();
    assert!(waited.met && waited.closed_ms.is_some(), "read a while yet: {waited:?}");

    let later = opened(&app, "exit 0", CloseAfterExit::After(Duration::from_secs(4)));
    app.event_until(&later, |kind| matches!(kind, EventKind::Exited { .. }));
    app.connection.shutdown().unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
    let again = connect(&dir, ClientKind::App);
    assert!(again.list().iter().any(|summary| summary.record.handle == later));
    wait_until("the ended terminal to go", || {
        again.list().iter().all(|summary| summary.record.handle != later)
    });
    assert!(again.list().iter().any(|summary| summary.record.handle == agents));
}

/// Every event of a terminal comes in order, each a version past the one before, the first that
/// it opened, carrying it at that version; and a list gives it at the version of the last event
/// it takes in, so a client applies only what comes after.
#[test]
fn a_terminals_events_come_in_versions_the_first_that_it_opened() {
    let dir = test_dir("versions");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::App);
    let handle = opened(&app, "echo hi; exit 3", CloseAfterExit::Never);
    let mut events = Vec::new();
    while !events.iter().any(|(_, kind)| matches!(kind, EventKind::Exited { .. })) {
        let event = app.events.recv_timeout(super::WAIT).unwrap();
        if event.handle == handle {
            events.push((event.version, event.kind));
        }
    }
    let Some((first, EventKind::Opened { terminal })) = events.first() else {
        panic!("the first event isn't that it opened: {events:?}");
    };
    assert_eq!(terminal.version, *first);
    assert!(events.windows(2).all(|pair| pair[0].0 < pair[1].0), "{events:?}");
    let exited = events.last().map(|(version, _)| *version).unwrap();
    let listed = app.record(&handle);
    assert!(listed.version >= exited, "{} < {exited}", listed.version);
}

/// A line the terminal opens to type goes into its login shell once it's at its prompt, and the
/// terminal runs it as a person reads it, the shell staying once it's done.
#[test]
fn a_typed_line_goes_into_the_shell_at_its_prompt_and_is_what_the_terminal_runs() {
    let dir = test_dir("typed-line");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::App);
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(Path::new(env!("KOYO_TARGET_DIR")).to_path_buf()),
    };
    let line = "echo typed-$((40+2))";
    let record = app.opened(&OpenRequest::new(place, Program::Typed(line.into())));
    assert_eq!((record.runs.as_str(), record.display_title()), (line, line));
    let typed = app.connection.wait(&wait(&record.handle, WaitFor::Text, Some("^typed-42"), 20_000));
    assert!(typed.as_ref().is_ok_and(|typed| typed.met), "{typed:?}");
    assert!(app.record(&record.handle).pid.is_some(), "the shell stays");
}