//! The client against a stand-in host: a socket that answers line by line as the host does,
//! so what the client writes and how it reads replies and events is checked without Bun.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

mod support;

use std::path::Path;
use std::time::Duration;

use koyo_agent::client::{self, Client, ClientError, Heard, Mark};
use koyo_agent::protocol::events::Event;
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::methods::{ClientKind, Empty, ThreadParams, ThreadsRead, ThreadsWatch};
use koyo_agent::protocol::wire::{ErrorCode, HOST_VERSION, PROTOCOL};
use koyo_frame::{Behind, Side};
use serde_json::json;
use support::{HOST_RELEASE, RELEASE, hello, scratch, stand_in};

#[test]
fn replies_go_to_their_requests_and_events_to_the_channel_until_the_host_hangs_up() {
    let dir = scratch();
    let host = stand_in(&dir, |mut host| {
        host.greet("test", HOST_VERSION);
        let notice = json!({ "level": "warning", "message": "Claude Code needs signing in." });
        host.send(&json!({ "event": "host.notice", "params": notice }));
        let read = host.request();
        assert_eq!(read["method"], "threads.read");
        let error = json!({ "code": "thread_not_found", "message": "There is no such chat." });
        host.send(&json!({ "id": read["id"], "error": error }));
    });
    let connected = Client::over(
        koyo_daemon::connect(&dir.socket()).unwrap(),
        &hello(ClientKind::Test),
    )
    .unwrap();
    assert_eq!(connected.hello.version, HOST_VERSION);
    assert_eq!(connected.hello.pid, 4242);
    assert_eq!(
        (connected.hello.protocol, connected.hello.release.as_str()),
        (PROTOCOL, HOST_RELEASE)
    );
    assert_eq!(connected.mismatch, None);

    let thread_id = ThreadId("0193a2f0-6c1e-7b3a-9f21-4d5e6f708192".into());
    let refused = connected
        .client
        .request::<ThreadsRead>(&ThreadParams { thread_id });
    assert!(
        matches!(&refused, Err(ClientError::Host(error)) if error.code == ErrorCode::ThreadNotFound),
        "{refused:?}"
    );
    let heard = connected
        .events
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert!(
        matches!(&heard, Heard::Event(event) if matches!(&**event, Event::HostNotice(notice) if notice.message.contains("signing in"))),
        "{heard:?}"
    );

    host.join().unwrap();
    assert!(
        connected
            .events
            .recv_timeout(Duration::from_secs(5))
            .is_err()
    );
    assert!(connected.client.is_closed());
    let thread_id = ThreadId("0193a2f0-6c1e-7b3a-9f21-4d5e6f708192".into());
    let after = connected
        .client
        .request::<ThreadsRead>(&ThreadParams { thread_id });
    assert!(
        matches!(after, Err(ClientError::Io(_) | ClientError::Closed)),
        "{after:?}"
    );
}

#[test]
fn a_marked_requests_mark_comes_behind_the_events_sent_before_its_answer() {
    let dir = scratch();
    let host = stand_in(&dir, |mut host| {
        host.greet("test", HOST_VERSION);
        let marked = host.request();
        let notice = json!({ "level": "info", "message": "before the answer" });
        host.send(&json!({ "event": "host.notice", "params": notice }));
        host.send(&json!({ "id": marked["id"], "result": {} }));
        let unmarked = host.request();
        host.send(&json!({ "id": unmarked["id"], "result": {} }));
    });
    let connected = Client::over(
        koyo_daemon::connect(&dir.socket()).unwrap(),
        &hello(ClientKind::Test),
    )
    .unwrap();
    let params = ThreadParams {
        thread_id: ThreadId("0193a2f0-6c1e-7b3a-9f21-4d5e6f708192".into()),
    };

    (connected.client)
        .request_marked::<ThreadsRead>(&params, Mark(7))
        .unwrap();
    connected.client.request::<ThreadsRead>(&params).unwrap();
    host.join().unwrap();

    let heard: Vec<Heard> =
        std::iter::from_fn(|| connected.events.recv_timeout(Duration::from_secs(5)).ok())
            .collect();
    assert!(
        matches!(heard.as_slice(), [Heard::Event(_), Heard::Answered(Mark(7))]),
        "{heard:?}"
    );
}

#[test]
fn a_host_of_another_version_is_asked_to_shut_down_and_stops_listening() {
    let dir = scratch();
    let host = stand_in(&dir, |mut host| {
        host.greet("app", HOST_VERSION + 1);
        host.answer_shutdown();
    });
    client::stop_host(&dir, &hello(ClientKind::App)).unwrap();
    host.join().unwrap();
    assert!(koyo_daemon::connect(&dir.socket()).is_err());
    client::stop_host(&dir, &hello(ClientKind::App)).unwrap();
}

#[test]
fn a_host_of_another_protocol_is_asked_to_shut_down_all_the_same() {
    let dir = scratch();
    let host = stand_in(&dir, |mut host| {
        host.greet_speaking("app", PROTOCOL + 1, HOST_VERSION + 1, true);
        host.answer_shutdown();
    });
    client::stop_host(&dir, &hello(ClientKind::App)).unwrap();
    host.join().unwrap();
    assert!(koyo_daemon::connect(&dir.socket()).is_err());
}

/// Says hello to a stand-in host speaking `protocol`, and gives how the two stand.
fn meeting(protocol: u32) -> Option<Behind> {
    let dir = scratch();
    let host = stand_in(&dir, move |mut host| {
        host.greet_speaking("test", protocol, HOST_VERSION, false);
    });
    let stream = koyo_daemon::connect(&dir.socket()).unwrap();
    let connected = Client::over(stream, &hello(ClientKind::Test)).unwrap();
    host.join().unwrap();
    let mismatch = connected.mismatch.clone();
    let agreed = connected.agreed();
    match &mismatch {
        Some(mismatch) => assert!(
            matches!(&agreed, Err(ClientError::Mismatch(refused)) if refused == mismatch),
            "{:?}",
            agreed.err()
        ),
        None => assert!(agreed.is_ok()),
    }
    mismatch
}

#[test]
fn a_host_of_another_protocol_says_which_side_is_behind_and_one_of_the_same_agrees() {
    for (protocol, side, needs, said) in [
        (
            PROTOCOL + 1,
            Side::Client,
            HOST_RELEASE,
            "this Koyo is behind the agent host, and needs Koyo 0.9.0 or later",
        ),
        (
            PROTOCOL - 1,
            Side::Host,
            RELEASE,
            "the agent host is behind this Koyo, and needs Koyo 1.0.0 or later",
        ),
    ] {
        let mismatch = meeting(protocol).unwrap();
        let needs = needs.to_owned();
        assert_eq!(mismatch, Behind { side, needs });
        assert_eq!(ClientError::Mismatch(mismatch).to_string(), said);
    }
    assert_eq!(meeting(PROTOCOL), None, "whatever its build");
}

#[test]
fn a_host_of_another_protocol_is_asked_nothing_past_its_hello() {
    let dir = scratch();
    let host = stand_in(&dir, |mut host| {
        host.greet_speaking("app", PROTOCOL + 1, HOST_VERSION, false);
    });
    let asked =
        client::request_if_running::<ThreadsWatch>(&dir, &hello(ClientKind::App), &Empty {});
    host.join().unwrap();
    assert!(
        matches!(&asked, Err(ClientError::Mismatch(mismatch)) if mismatch.side == Side::Client),
        "{asked:?}"
    );
}

#[test]
fn the_host_starts_for_its_koyo_with_only_the_environment_it_needs_in_its_folder() {
    let dir = koyo_daemon::agent_host::dir(Path::new("/data"));
    assert_eq!(dir.socket(), Path::new("/data/agents/host.sock"));
    assert_eq!(
        koyo_daemon::agent_host::machine_file(&dir),
        Path::new("/data/agents/machine.json")
    );
    let koyo = Path::new("/Applications/Koyo.app/Contents/MacOS/koyo");
    let command = client::host_command(Path::new("/app/koyo-agent-host"), koyo, &[], &dir);
    assert_eq!(command.get_current_dir(), Some(Path::new("/data/agents")));
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(args, ["--koyo", "/Applications/Koyo.app/Contents/MacOS/koyo"]);
    let kept: Vec<_> = command
        .get_envs()
        .map(|(name, _)| name.to_owned())
        .collect();
    assert!(kept.iter().all(|name| {
        [
            "HOME",
            "USER",
            "LOGNAME",
            "SHELL",
            "TMPDIR",
            "LANG",
            "KOYO_DATA_DIR",
            "KOYO_LOG",
            "KOYO_AGENT_PROVIDER",
        ]
        .iter()
        .any(|kept| name == kept)
    }));
}
