//! Exec: its request, its streams relayed byte for byte, a terminal's size, signals, the exit
//! status, and the process ended when its `Process` is dropped.

use std::io::{Read, Write as _};
use std::thread;

use koyo_incus::testing::{Exec, Program, Reply, Standin};
use koyo_incus::{Cause, Command, IncusError, Output, Piped, Size, Terminal};
use serde_json::{Value, json};

use super::config;

/// A stand-in whose execs run the program their command names ([`Program::named`]).
fn standin(name: &str) -> Standin {
    Standin::start(name, |request| match Exec::of(request) {
        Some(exec) => Reply::Exec(Program::named(&exec.argv)),
        None => Reply::Error(404, "not found".to_owned()),
    })
    .unwrap()
}

fn command(argv: &[&str]) -> Command {
    Command {
        argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
        environment: config(&[("CLAUDE_CODE_OAUTH_TOKEN", "sk-secret"), ("HOME", "/home/koyo")]),
        user: 1000,
        group: 1000,
        cwd: "/var/lib/koyo/work/web".to_owned(),
    }
}

fn read_to_end(mut output: Output) -> Vec<u8> {
    let mut bytes = Vec::new();
    output.read_to_end(&mut bytes).unwrap();
    bytes
}

/// Reads `output` until what it has read ends with `expected`.
fn read_until(output: &mut Output, expected: &[u8]) -> Vec<u8> {
    let mut read = Vec::new();
    let mut chunk = [0; 4096];
    while !read.ends_with(expected) {
        let count = output.read(&mut chunk).unwrap();
        assert!(count > 0, "the output ended at {:?}", String::from_utf8_lossy(&read));
        read.extend_from_slice(&chunk[..count]);
    }
    read
}

/// What the stand-in received on the control socket, as JSON.
fn control_messages(standin: &Standin) -> Vec<Value> {
    standin
        .events()
        .iter()
        .filter_map(|event| event.strip_prefix("control "))
        .map(|message| serde_json::from_str(message).unwrap())
        .collect()
}

#[test]
fn a_piped_exec_relays_its_streams_byte_for_byte_and_exits_with_its_status() {
    let standin = standin("exec-piped");
    let Piped { mut stdin, stdout, stderr, process } = standin.client().exec("web", &command(&["echo", "3"])).unwrap();
    standin.wait_for("pong control");
    standin.wait_for("pong 0");
    let sent: Vec<u8> = (0..1_u32 << 20).map(|at| (at.wrapping_mul(7) % 256) as u8).collect();
    let stdout = thread::spawn(move || read_to_end(stdout));
    let stderr = thread::spawn(move || read_to_end(stderr));
    stdin.write_all(&sent).unwrap();
    drop(stdin);
    assert_eq!(stdout.join().unwrap(), sent);
    assert_eq!(stderr.join().unwrap(), b"to stderr\n");
    assert_eq!(process.wait(), Ok(3));

    let requests = standin.requests();
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].target, "/1.0/instances/web/exec?project=koyo");
    let asked = json!({
        "command": ["echo", "3"],
        "environment": { "CLAUDE_CODE_OAUTH_TOKEN": "sk-secret", "HOME": "/home/koyo" },
        "user": 1000, "group": 1000, "cwd": "/var/lib/koyo/work/web",
        "interactive": false, "width": 0, "height": 0,
        "wait-for-websocket": true, "record-output": false,
    });
    assert_eq!(requests[0].json(), asked);
    let joined: Vec<&str> = requests[1..5].iter().map(|request| request.target.as_str()).collect();
    let websocket = "/1.0/operations/op-1/websocket?project=koyo&secret=secret-";
    assert_eq!(
        joined,
        ["control", "0", "1", "2"].map(|fd| format!("{websocket}{fd}"))
    );
    assert!(requests.iter().all(|request| !request.target.contains("sk-secret")));
}

#[test]
fn a_signal_reaches_the_process_and_ends_it() {
    let standin = standin("exec-signal");
    let Piped { stdin, stdout, stderr, process } = standin.client().exec("web", &command(&["echo", "0"])).unwrap();
    process.signal(15).unwrap();
    assert_eq!(read_to_end(stdout), b"");
    assert_eq!(read_to_end(stderr), b"to stderr\n");
    assert_eq!(process.wait(), Ok(143));
    assert_eq!(control_messages(&standin), [json!({ "command": "signal", "signal": 15 })]);
    drop(stdin);
}

#[test]
fn a_program_not_found_exits_127_and_one_never_started_says_why() {
    let standin = standin("exec-missing");
    let client = standin.client();
    let missing = client.exec("web", &command(&["missing"])).unwrap();
    standin.wait_for("closed op-1");
    assert_eq!(read_to_end(missing.stdout), b"");
    assert_eq!(missing.process.wait(), Ok(127));

    let unstartable = client.exec("web", &command(&["unstartable"])).unwrap();
    let expected = IncusError {
        operation: "exec unstartable in instance web".to_owned(),
        cause: Cause::Incus {
            code: 400,
            message: "Failed to run: chdir /nowhere: no such file or directory".to_owned(),
        },
    };
    assert_eq!(unstartable.process.wait(), Err(expected));
}

#[test]
fn a_terminal_echoes_resizes_and_exits_with_its_status() {
    let standin = standin("exec-terminal");
    let size = Size { width: 80, height: 24 };
    let Terminal { mut input, mut output, window, process } =
        standin.client().exec_terminal("web", &command(&["echo", "5"]), size).unwrap();
    standin.wait_for("pong control");
    input.write_all(b"ls -la\r").unwrap();
    assert_eq!(read_until(&mut output, b"ls -la\r"), b"ls -la\r");
    window.resize(Size { width: 100, height: 40 }).unwrap();
    assert_eq!(read_until(&mut output, b"resized 100x40\r\n"), b"resized 100x40\r\n");
    input.write_all(&[4]).unwrap();
    assert_eq!(read_to_end(output), b"");
    assert_eq!(process.wait(), Ok(5));

    let asked = standin.requests()[0].json();
    assert_eq!((&asked["interactive"], &asked["width"], &asked["height"]), (&json!(true), &json!(80), &json!(24)));
    let resized = json!({ "command": "window-resize", "args": { "width": "100", "height": "40" } });
    assert_eq!(control_messages(&standin), [resized]);
    let joined: Vec<String> = standin.requests().into_iter().map(|request| request.target).filter(|target| target.contains("/websocket")).collect();
    assert_eq!(joined.len(), 2, "{joined:?}");
}

#[test]
fn dropping_the_process_ends_it_as_killing_the_client_does() {
    let standin = standin("exec-drop");
    let size = Size { width: 80, height: 24 };
    let Terminal { mut input, mut output, window, process } =
        standin.client().exec_terminal("web", &command(&["echo", "0"]), size).unwrap();
    input.write_all(b"sleep 1000\r").unwrap();
    read_until(&mut output, b"sleep 1000\r");
    drop(process);
    standin.wait_for("killed");
    assert_eq!(read_to_end(output), b"");
    assert!(standin.events().contains(&"exited 137".to_owned()));
    assert!(window.resize(size).is_err());
}

#[test]
fn an_exec_ends_as_its_own_stand_in_says_though_another_is_started_for_its_name() {
    let first = standin("exec-twin");
    let Piped { stdin, process, .. } = first.client().exec("web", &command(&["echo", "0"])).unwrap();
    let second = Standin::start("exec-twin", |_| Reply::Exec(Program::exits(137))).unwrap();
    let ended = second.client().exec("web", &command(&["echo", "0"])).unwrap();
    second.wait_for("closed op-1");
    process.signal(15).unwrap();
    assert_eq!(process.wait(), Ok(143));
    drop((stdin, ended));
}
