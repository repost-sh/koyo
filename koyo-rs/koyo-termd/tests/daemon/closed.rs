//! A terminal closed a moment ago, as the app's clean-up closes one the moment its program
//! ends: gone from every list at once, yet still read by its handle for a while, its last
//! screen, the tail of its output and how its program ended, and refusing whatever would
//! change it.

use std::path::Path;

use koyo_term_control::catalog::Scope;
use koyo_term_control::exec::Executor;
use koyo_term_control::{
    AttachOptions, ClientError, ClientKind, CloseAfterExit, ErrorCode, EventKind, Handle,
    ProtocolError, SendRequest, Size,
};
use serde_json::{Value, json};

use super::{Client, StopOnDrop, connect, connect_from, test_dir};

/// An agent's executor over `relay`, as the MCP relay makes one.
fn agent(relay: &Client) -> Executor {
    Executor::new(relay.connection.clone(), relay.welcome.actor.clone(), &Scope::AGENT)
}

/// Opens a terminal running `script` through sh, waits for its program to end, and closes it at
/// once, as the app's clean-up does: its handle once the daemon said it's closed.
fn ended_and_closed(app: &Client, script: &str) -> Handle {
    let cwd = Path::new(env!("KOYO_TARGET_DIR"));
    let record = app.open(cwd, &["/bin/sh", "-c", script]);
    let handle = record.handle;
    app.event_until(&handle, |kind| matches!(kind, EventKind::Exited { .. }));
    app.connection.close_terminal(&handle).unwrap();
    app.event_until(&handle, |kind| matches!(kind, EventKind::Closed));
    handle
}

fn refusal<T>(called: Result<T, ClientError>) -> ProtocolError {
    match called {
        Err(ClientError::Protocol(error)) => error,
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("a closed terminal took it"),
    }
}

fn lines(read: &Value) -> Vec<&str> {
    (read["lines"].as_array().unwrap().iter())
        .filter_map(Value::as_str)
        .collect()
}

/// The owner's case: an agent opens `sleep-5`, waits for it to exit, and the app closes it the
/// moment it does. The wait is answered with the exit, and the terminal still answers by the
/// handle `terminal_open` gave, saying when it was closed.
#[test]
fn an_agent_waiting_on_a_terminal_the_app_closes_as_it_exits_is_told_how_it_ended() {
    let dir = test_dir("closed-waited");
    let _stop = StopOnDrop(dir.clone());
    let checkout = std::fs::canonicalize(env!("KOYO_CHECKOUT")).unwrap();
    let app = connect(&dir, ClientKind::App);
    let relay = connect_from(&dir, ClientKind::Relay, Some(checkout));
    let agent = agent(&relay);
    let opened = agent
        .call("terminal_open", json!({ "command": ["/bin/sh", "-c", "sleep 5; exit 0"] }))
        .unwrap();
    let handle = opened.structured["terminal"]["terminal"]
        .as_str()
        .unwrap()
        .to_owned();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let handle = Handle(handle.clone());
            app.event_until(&handle, |kind| matches!(kind, EventKind::Exited { .. }));
            app.connection.close_terminal(&handle).unwrap();
            app.event_until(&handle, |kind| matches!(kind, EventKind::Closed));
        });
        let waited = agent
            .call(
                "terminal_wait",
                json!({ "terminal": handle, "for": "exited", "timeoutMs": 20_000 }),
            )
            .unwrap();
        assert_eq!(waited.structured["met"], true, "{waited:?}");
        assert_eq!(waited.structured["exit"]["code"], 0, "{waited:?}");
    });
    assert!(
        (app.list().iter()).all(|terminal| terminal.record.handle.0 != handle),
        "a closed terminal leaves the list"
    );

    let again = agent
        .call("terminal_wait", json!({ "terminal": handle, "for": "exited", "timeoutMs": 1000 }))
        .unwrap();
    assert_eq!(again.structured["met"], true, "{again:?}");
    assert_eq!(again.structured["exit"]["code"], 0, "{again:?}");
    assert!(again.structured["closedAt"].is_u64(), "{again:?}");
    assert!(again.summary.contains("exited 0; the terminal was closed"), "{again:?}");
    let by_handle = agent
        .call("terminal_read", json!({ "terminal": handle }))
        .unwrap();
    let header = &by_handle.structured["header"];
    assert_eq!((&header["status"], &header["exit"]["code"]), (&json!("exited"), &json!(0)));
    assert_eq!(header["closedAt"], again.structured["closedAt"]);
}

/// A wait pending on a terminal whose program only ends as it's closed is answered with that
/// end, not with the terminal gone.
#[test]
fn a_wait_pending_as_its_terminal_is_closed_is_answered_with_the_exit() {
    let dir = test_dir("closed-pending");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::App);
    let relay = connect(&dir, ClientKind::Relay);
    let agent = agent(&relay);
    let cwd = Path::new(env!("KOYO_TARGET_DIR"));
    let record = app.open(cwd, &["/bin/sh", "-c", "exec sleep 600"]);
    let handle = record.handle.0.clone();
    let waited = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let wait = json!({ "terminal": handle, "for": "exited", "timeoutMs": 20_000 });
            agent.call("terminal_wait", wait)
        });
        app.connection.close_terminal(&record.handle).unwrap();
        waiting.join().unwrap()
    })
    .unwrap();
    assert_eq!(waited.structured["met"], true, "{waited:?}");
    assert_eq!(waited.structured["exit"]["signal"], 1, "hung up as it closed: {waited:?}");
}

/// Within the window a closed terminal reads as it ended: its last screen, with how its
/// program ended, and its output at the cursors it had, a read from where the last ended
/// getting what follows, which is nothing.
#[test]
fn a_closed_terminal_reads_as_it_ended() {
    let dir = test_dir("closed-reads");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::App);
    let relay = connect(&dir, ClientKind::Relay);
    let agent = agent(&relay);
    let handle = ended_and_closed(&app, "printf 'first\\nlast words\\n'; exit 3");

    let screen = agent
        .call("terminal_read", json!({ "terminal": handle }))
        .unwrap()
        .structured;
    assert_eq!(lines(&screen)[..2], ["first", "last words"], "{screen}");
    assert_eq!(screen["header"]["status"], "exited");
    assert_eq!(screen["header"]["exit"]["code"], 3, "{screen}");
    let stream = agent
        .call("terminal_read", json!({ "terminal": handle, "mode": "stream", "cursor": 0 }))
        .unwrap()
        .structured;
    assert_eq!(stream["text"], "first\nlast words\n", "{stream}");
    assert_eq!((&stream["truncated"], &stream["oldestCursor"]), (&json!(false), &json!(0)));
    let next = stream["nextCursor"].clone();
    let after = agent
        .call("terminal_read", json!({ "terminal": handle, "mode": "stream", "cursor": next }))
        .unwrap()
        .structured;
    assert_eq!((&after["text"], &after["nextCursor"]), (&json!(""), &next));
    let waited = agent
        .call("terminal_wait", json!({ "terminal": handle, "for": "exited" }))
        .unwrap();
    assert_eq!(waited.structured["exit"]["code"], 3, "{waited:?}");
    let found = relay.connection.get_terminal(&handle).unwrap();
    assert_eq!(found.summary.record.exit.and_then(|exit| exit.code), Some(3));
    let closed_at = found.closed_ms.unwrap();
    let record = &found.summary.record;
    assert_eq!((record.status_reason.as_str(), record.pid), ("closed", None));
    assert_eq!(screen["header"]["closedAt"], closed_at);
    let log = agent
        .call("terminal_log", json!({ "terminal": handle }))
        .unwrap();
    assert_eq!(log.structured["entries"], json!([]), "its logs went with its folder: {log:?}");
}

/// What's kept of a closed terminal's output is its last 1,000 lines, and at most 256 KB of
/// whole lines, whichever is less: a read from before them says the rest is gone.
#[test]
fn a_closed_terminal_keeps_its_last_thousand_lines_within_256_kb() {
    let dir = test_dir("closed-tail");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::App);
    let numbered = ended_and_closed(&app, "seq 1 1500");
    let read = app.connection.read_stream(&numbered, Some(0), Some(1 << 20)).unwrap();
    let lines: Vec<&str> = read.text.lines().collect();
    assert!(read.truncated && read.oldest > 0, "{read:?}");
    assert_eq!((lines.len(), lines[0], lines[999]), (1000, "501", "1500"));

    let wide = "i=0; while [ $i -lt 200 ]; do printf '%02000d\\n' $i; i=$((i+1)); done";
    let wide = ended_and_closed(&app, wide);
    let read = app.connection.read_stream(&wide, Some(0), Some(1 << 20)).unwrap();
    let lines: Vec<&str> = read.text.lines().collect();
    assert!(read.truncated, "{:?}", &read.text[..80]);
    assert!(read.text.len() <= 256 * 1024, "{}", read.text.len());
    assert!(lines.iter().all(|line| line.len() == 2000), "whole lines only");
    assert_eq!(lines.len(), 256 * 1024 / 2002, "each line and its CR LF, as many as fit");
    assert!(lines.last().unwrap().ends_with("0199"));
}

/// A closed terminal refuses whatever would change it, saying it was closed.
#[test]
fn a_closed_terminal_refuses_what_would_change_it() {
    let dir = test_dir("closed-refuses");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::App);
    let relay = connect(&dir, ClientKind::Relay);
    let handle = ended_and_closed(&app, "exit 0");
    let agent = &relay.connection;
    let send = SendRequest {
        handle: handle.clone(),
        text: Some("echo again".into()),
        paste: None,
        keys: Vec::new(),
        enter: true,
    };
    let refused = [
        refusal(agent.send(&send)),
        refusal(agent.claim(&handle)),
        refusal(agent.respawn(&handle, None, CloseAfterExit::Never)),
        refusal(agent.pin(&handle, Some((80, 24)))),
        refusal(agent.attach(&handle, AttachOptions::new(Some(Size::cells(80, 24)), None))),
        refusal(app.connection.close_terminal(&handle)),
    ];
    for error in refused {
        assert_eq!(error.code, ErrorCode::Exited, "{error:?}");
        assert!(error.message.contains("closed"), "{error:?}");
    }
    let through_the_catalog = agent_send(&relay, &handle);
    let code = through_the_catalog.code;
    assert_eq!(code, ErrorCode::Exited, "{through_the_catalog:?}");
}

/// What `terminal_send` answers of a closed terminal.
fn agent_send(relay: &Client, handle: &Handle) -> ProtocolError {
    let send = json!({ "terminal": handle, "text": "echo again", "enter": true });
    agent(relay).call("terminal_send", send).unwrap_err()
}
