//! The logs end to end (`docs/terminals.md` 5.8): what the person and an agent did, and the
//! commands the shell ran, read on by offset through the connection, as the app and the MCP
//! read them.

use koyo_term_control::{
    ActivityEntry, ActorKind, ClientError, ClientKind, CommandRecord, ErrorCode, EventKind, Handle,
    HumanInput, LogFrom, LogKind, PROTOCOL, RequestBody, ResponseBody, Status,
};
use serde::de::DeserializeOwned;

use super::status::open_zsh;
use super::{Client, StopOnDrop, connect, test_dir, wait_until};

fn entries<T: DeserializeOwned>(client: &Client, handle: &Handle, kind: LogKind) -> Vec<T> {
    let read = client.log(handle, kind, LogFrom::Offset(0));
    (read.lines.iter())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn the_logs_keep_who_did_what_and_every_command_the_shell_ran() {
    let dir = test_dir("logs");
    let _stop = StopOnDrop(dir.clone());
    let person = connect(&dir, ClientKind::App);
    let agent = connect(&dir, ClientKind::Relay);
    let terminal = open_zsh(&person, &dir);
    let handle = terminal.handle;
    let (index, _) = person.attach(&handle, None);
    let idle = |record: &koyo_term_control::TerminalRecord| {
        record.status == Status::Idle && record.status_reason == "prompt"
    };
    let record = || {
        (person.list().into_iter())
            .find(|summary| summary.record.handle == handle)
            .unwrap()
            .record
    };
    wait_until("the prompt", || idle(&record()));

    for key in ["e", "c", "h", "o", " ", "h", "i", "\r"] {
        person.connection.input(index, key.as_bytes()).unwrap();
    }
    person.event_until(&handle, |kind| {
        matches!(
            kind,
            EventKind::Logged {
                log: LogKind::Commands,
                ..
            }
        )
    });
    let (agent_index, _) = agent.attach(&handle, None);
    let claim = RequestBody::Claim {
        handle: handle.clone(),
        takeover: false,
        reason: None,
    };
    agent.connection.request(claim).unwrap();
    agent.connection.input(agent_index, b"false\r").unwrap();
    wait_until("the second command", || {
        entries::<CommandRecord>(&person, &handle, LogKind::Commands).len() == 2
    });

    let commands: Vec<CommandRecord> = entries(&person, &handle, LogKind::Commands);
    assert_eq!(commands[0].id, 1);
    assert_eq!(commands[0].command, "echo hi");
    assert_eq!(commands[0].exit_code, Some(0));
    assert_eq!(commands[0].output, "hi");
    assert_eq!(
        commands[0].by.as_ref().map(|by| by.kind),
        Some(ActorKind::Human)
    );
    assert_eq!(commands[1].id, 2);
    assert_eq!(commands[1].command, "false");
    assert_eq!(commands[1].exit_code, Some(1));
    assert_eq!(
        commands[1].by.as_ref().map(|by| by.kind),
        Some(ActorKind::Agent)
    );
    assert!(commands[0].first_offset < commands[0].last_offset);

    wait_until("the enter key's line, after the pause", || {
        let activity: Vec<ActivityEntry> = entries(&person, &handle, LogKind::Activity);
        activity.iter().any(|entry| entry.action == "pressed enter")
    });
    let activity: Vec<ActivityEntry> = entries(&person, &handle, LogKind::Activity);
    let actions: Vec<&str> = activity.iter().map(|entry| entry.action.as_str()).collect();
    assert!(actions[0].starts_with("opened /bin/zsh -i"), "{actions:?}");
    let typed = activity
        .iter()
        .find(|entry| entry.action == "typed \"echo hi\"")
        .unwrap();
    assert_eq!(typed.human, Some(HumanInput::Typed("echo hi".into())));
    assert_eq!(typed.command, "type \"echo hi\"");
    let at = |action: &str| actions.iter().position(|a| *a == action).unwrap();
    assert!(at("typed \"echo hi\"") < at("pressed enter"));
    assert!(at("pressed enter") < at("took control"));
    assert!(at("took control") < at("typed \"false\""));
    let typed = &activity[at("typed \"false\"")];
    assert_eq!(typed.actor.kind, ActorKind::Agent);
    assert_eq!(typed.human, None, "an agent's input isn't the person's");

    let end = agent.log(&handle, LogKind::Activity, LogFrom::Offset(0));
    assert!(end.end);
    let after = agent.log(&handle, LogKind::Activity, LogFrom::Offset(end.next));
    assert!(after.lines.is_empty());
    let tail = agent.log(&handle, LogKind::Activity, LogFrom::Tail(0));
    assert_eq!(tail.next, end.next, "an empty tail is where the log ends");
}

/// The output reads as text from an offset on, as the activity panel's Output tab and the
/// MCP's stream read page through it.
#[test]
fn the_output_reads_as_text_from_where_the_last_read_ended() {
    let dir = test_dir("stream");
    let _stop = StopOnDrop(dir.clone());
    let person = connect(&dir, ClientKind::App);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let shell = ["/usr/bin/env", "PS1=% ", "/bin/sh", "-i"];
    let (terminal, _) = person.open("stream", &cwd, &shell, false);
    let handle = terminal.handle;
    let (index, _) = person.attach(&handle, None);
    let read = |since: Option<u64>| {
        let request = RequestBody::ReadStream {
            handle: handle.clone(),
            since,
            max_bytes: None,
        };
        match person.connection.request(request).unwrap() {
            ResponseBody::Stream { text, next, .. } => (text, next),
            other => panic!("not a stream: {other:?}"),
        }
    };
    wait_until("the prompt", || read(None).0.contains('%'));
    let (_, mark) = read(None);
    person
        .connection
        .input(index, b"printf '\\033[1mbold\\033[0m\\n'\r")
        .unwrap();
    wait_until("the output since the mark", || {
        read(Some(mark)).0.contains("\nbold\n")
    });
    let (text, next) = read(Some(mark));
    assert!(!text.contains('\x1b'), "{text:?}");
    assert_eq!(read(Some(next)).0, "", "nothing new since");
}

/// A screenshot is read by the path its log gives, under the terminal's folder and nowhere
/// else, and the daemon says what it is with its log's tail: all through the connection, as a
/// client on another machine reads them.
#[test]
fn screenshots_and_diagnostics_are_read_through_the_connection() {
    let dir = test_dir("reads");
    let _stop = StopOnDrop(dir.clone());
    let client = connect(&dir, ClientKind::App);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let (terminal, _) = client.open("reads", &cwd, &["/bin/sh", "-c", "sleep 30"], false);
    let handle = terminal.handle;
    let shots = dir.terminal(&handle).join("screenshots");
    std::fs::create_dir_all(&shots).unwrap();
    std::fs::write(shots.join("one.png"), b"\x89PNG").unwrap();
    let screenshot = |path: &str| {
        let read = RequestBody::ReadScreenshot {
            handle: handle.clone(),
            path: path.to_owned(),
        };
        client.connection.request(read)
    };
    match screenshot("screenshots/one.png").unwrap() {
        ResponseBody::Screenshot { bytes } => assert_eq!(bytes, b"\x89PNG"),
        other => panic!("{other:?}"),
    }
    for outside in [
        "../../registry.json",
        "/etc/hosts",
        "screenshots/../../../daemon.log",
        "",
    ] {
        match screenshot(outside) {
            Err(ClientError::Protocol(error)) => {
                assert_eq!(error.code, ErrorCode::InvalidArgument, "{outside}");
            }
            other => panic!("{outside}: {other:?}"),
        }
    }

    let diagnostics = match client
        .connection
        .request(RequestBody::Diagnostics {
            log_bytes: 64 << 10,
        })
        .unwrap()
    {
        ResponseBody::Diagnostics(diagnostics) => diagnostics,
        other => panic!("{other:?}"),
    };
    assert_eq!(diagnostics.protocol, PROTOCOL);
    assert_eq!(diagnostics.terminals, 1);
    assert!(diagnostics.clients >= 1);
    assert!(
        (diagnostics.log.iter()).any(|line| line.contains("opened: reads")),
        "{:?}",
        diagnostics.log
    );
}
