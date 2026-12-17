//! Catch-up end to end: a client that stops reading falls behind a flood, is told it's
//! lagging, and once it reads again gets a fresh snapshot and the stream from there on, its
//! screen the live one. A client attached again from where it was, in a new session, is sent
//! what it missed and nothing more. Every attach is a view of its own: two of one session show
//! the terminal side by side, and dropping one leaves the other. A stream that names its
//! terminal twice is ended.

use std::time::Instant;

use bytes::Bytes;
use futures::channel::mpsc;
use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_client::TerminalServiceClient;
use koyo_term_control::client::{Frame, MAX_MESSAGE, SESSION_HEADER};
use koyo_term_control::{ClientKind, Handle, Hello, Size, TermDir};
use koyo_term_engine::{Engine, TextFormat};

use super::{Client, ECHOER, Shows as _, StopOnDrop, WAIT, connect, test_dir, wait_until};

/// A terminal shown on a stream read only when the test says, as a client that falls behind
/// reads it: an attach of a session's, through a channel of its own to the daemon's socket.
struct ByHand {
    stream: tonic::Streaming<pb::AttachResponse>,
    typed: mpsc::UnboundedSender<pb::AttachRequest>,
}

impl ByHand {
    /// Shows `handle` in `client`'s session, and reads through the first snapshot.
    fn attach(dir: &TermDir, client: &Client, handle: &Handle) -> ByHand {
        let mut by_hand = ByHand::open(dir, client, handle);
        loop {
            if let pb::attach_response::Kind::Snapshot(chunk) = by_hand.message()
                && chunk.chunk + 1 == chunk.of
            {
                return by_hand;
            }
        }
    }

    /// Shows `handle` in `client`'s session, read as far as its answer.
    fn open(dir: &TermDir, client: &Client, handle: &Handle) -> ByHand {
        let (typed, asked) = mpsc::unbounded();
        typed.unbounded_send(start(handle)).unwrap();
        let mut request = tonic::Request::new(asked);
        let session = client.welcome.session.parse().unwrap();
        request.metadata_mut().insert(SESSION_HEADER, session);
        let socket = koyo_daemon::connect(&dir.socket()).unwrap();
        let stream = koyo_rpc::runtime().unwrap().block_on(async move {
            let (channel, _ended) = koyo_rpc::channel::on(socket).await.unwrap();
            let mut rpc = TerminalServiceClient::new(channel).max_decoding_message_size(MAX_MESSAGE);
            rpc.attach(request).await.unwrap().into_inner()
        });
        let mut by_hand = ByHand { stream, typed };
        assert!(matches!(by_hand.message(), pb::attach_response::Kind::Attached(_)));
        by_hand
    }

    /// The next message, or the status the stream ended with.
    fn received(&mut self) -> Result<Option<pb::AttachResponse>, tonic::Status> {
        let next = async { tokio::time::timeout(WAIT, self.stream.message()).await };
        koyo_rpc::runtime().unwrap().block_on(next).unwrap()
    }

    /// The next message, which comes before the stream's end.
    fn message(&mut self) -> pb::attach_response::Kind {
        let message = self.received().unwrap().unwrap_or_else(|| panic!("the stream ended"));
        message.kind.unwrap()
    }

    fn type_in(&self, text: &str) {
        let input = pb::attach_request::Kind::Input(Bytes::copy_from_slice(text.as_bytes()));
        self.typed.unbounded_send(pb::AttachRequest { kind: Some(input) }).unwrap();
    }
}

/// The first message of a stream that shows `handle`.
fn start(handle: &Handle) -> pb::AttachRequest {
    let start = pb::AttachStart {
        handle: handle.0.clone(),
        size: Some(Size::cells(80, 24).into()),
        mode: pb::AttachMode::Control.into(),
        since_offset: None,
        lead: false,
    };
    pb::AttachRequest {
        kind: Some(pb::attach_request::Kind::Start(start)),
    }
}

/// The live screen's rows, as the daemon reads them.
fn live_screen(client: &Client, handle: &Handle) -> Vec<String> {
    client.screen(handle).lines
}

/// The rows of `text` up to its last that isn't blank.
fn rows(text: &str) -> Vec<String> {
    let mut rows: Vec<String> = text
        .lines()
        .map(|line| line.trim_end().to_owned())
        .collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

/// A client whose engine restores another's snapshots is caught up with the newest output the
/// daemon holds that its queue can take: never more, or it would fall behind again at once and
/// never catch up.
#[test]
fn a_client_of_another_engine_that_falls_behind_is_sent_the_newest_output_it_can_take() {
    let dir = test_dir("catchup-raw");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::Cli);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let flood = ["/bin/sh", "-c", "read go; seq 1 2000000; echo flooded; exec cat"];
    let handle = app.open("flood-raw", &cwd, &flood, false).0.handle;
    let another = Hello {
        snapshot_format: None,
        ..super::hello(ClientKind::App, None)
    };
    let (connection, events) = super::own(&dir).connection(&another).unwrap();
    let welcome = connection.welcome().clone();
    let other = Client {
        connection,
        events,
        welcome,
    };
    let mut slow = ByHand::open(&dir, &other, &handle);
    slow.type_in("go\r");
    wait_until("the flood to end", || {
        live_screen(&app, &handle)
            .iter()
            .any(|row| row == "flooded")
    });
    let deadline = Instant::now() + WAIT;
    let mut lagging = false;
    let mut caught_up = Vec::new();
    while !caught_up.windows(7).any(|seen| seen == b"flooded") {
        assert!(Instant::now() < deadline, "no catch-up (lagging: {lagging})");
        match slow.message() {
            pb::attach_response::Kind::Lagging(_) => lagging = true,
            pb::attach_response::Kind::Snapshot(_) => panic!("a snapshot, to another engine"),
            pb::attach_response::Kind::Output(output) if lagging => {
                caught_up.extend_from_slice(&output.data);
            }
            _ => {}
        }
    }
    assert!(lagging, "the client never fell behind");
}

#[test]
fn a_client_that_falls_behind_catches_up_from_a_snapshot() {
    let dir = test_dir("catchup");
    let _stop = StopOnDrop(dir.clone());
    let app = connect(&dir, ClientKind::Cli);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let flood = [
        "/bin/sh",
        "-c",
        "read go; seq 1 2000000; echo flooded; exec cat",
    ];
    let handle = app.open("flood", &cwd, &flood, false).0.handle;
    let slow_session = connect(&dir, ClientKind::App);
    let mut slow = ByHand::attach(&dir, &slow_session, &handle);
    slow.type_in("go\r");
    wait_until("the flood to end", || {
        live_screen(&app, &handle)
            .iter()
            .any(|row| row == "flooded")
    });

    let deadline = Instant::now() + WAIT;
    let mut lagging = false;
    let mut snapshot = Vec::new();
    let mut caught_up: Option<(Engine, u64)> = None;
    while caught_up.is_none() {
        assert!(
            Instant::now() < deadline,
            "no catch-up (lagging: {lagging})"
        );
        match slow.message() {
            pb::attach_response::Kind::Lagging(_) => lagging = true,
            pb::attach_response::Kind::Snapshot(chunk) if lagging => {
                snapshot.extend_from_slice(&chunk.data);
                if chunk.chunk + 1 == chunk.of {
                    caught_up = Some((Engine::restore(&snapshot).unwrap(), chunk.offset));
                }
            }
            _ => {}
        }
    }
    let (mut engine, mut offset) = caught_up.unwrap();
    let text = engine.screen_text(TextFormat::Plain).unwrap();
    let live = rows(&live_screen(&app, &handle).join("\n"));
    assert!(rows(&text).ends_with(&live), "{text}\n---\n{live:?}");

    slow.type_in("after\r");
    while !engine
        .screen_text(TextFormat::Plain)
        .unwrap()
        .contains("after\nafter")
    {
        assert!(Instant::now() < deadline, "no output after the catch-up");
        if let pb::attach_response::Kind::Output(output) = slow.message() {
            assert_eq!(output.offset, offset, "a gap after the snapshot");
            offset += output.data.len() as u64;
            engine.write(&output.data);
        }
    }
}

/// The first output or snapshot among `frames`.
fn first_on(frames: &crossbeam_channel::Receiver<Frame>) -> Frame {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match frames.recv_timeout(left) {
            Ok(frame @ (Frame::Output(_) | Frame::Snapshot(_))) => return frame,
            Ok(_) => {}
            Err(timeout) => panic!("nothing shown within {WAIT:?} ({timeout})"),
        }
    }
}

#[test]
fn a_client_attached_again_after_a_drop_is_sent_what_it_missed_and_no_snapshot() {
    let dir = test_dir("catchup-again");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let typist = connect(&dir, ClientKind::Cli);
    let handle = typist.open("echoer", &cwd, &ECHOER, false).0.handle;
    let typing = typist.attach_ready(&handle);
    let first = connect(&dir, ClientKind::App);
    let shown = first.attach_ready(&handle);
    typing.typist.input(b"one\r").unwrap();
    let (_, reached) = shown.output_until("got:one");
    first.connection.close();
    drop((shown, first));

    typing.typist.input(b"two\r").unwrap();
    typing.output_until("got:two");
    let again = connect(&dir, ClientKind::App);
    let shown = again.attach(&handle, Some(reached));
    assert_eq!(shown.offset, reached);
    match first_on(&shown.frames) {
        Frame::Output(output) => {
            assert_eq!(output.offset, reached);
            let missed = String::from_utf8_lossy(&output.bytes);
            assert!(missed.contains("got:two"), "{missed:?}");
            assert!(!missed.contains("got:one"), "{missed:?}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_attaches_of_one_session_are_two_views_and_dropping_one_leaves_the_other() {
    let dir = test_dir("catchup-shared");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let app = connect(&dir, ClientKind::App);
    let handle = app.open("echoer", &cwd, &ECHOER, false).0.handle;
    let first = app.attach_ready(&handle);
    let second = app.attach_ready(&handle);
    second.typist.input(b"one\r").unwrap();
    first.output_until("got:one");
    second.output_until("got:one");
    assert_eq!(app.record(&handle).attached_clients, 1);

    drop(second);
    first.typist.input(b"two\r").unwrap();
    first.output_until("got:two");
    assert!(!first.reading.is_finished(), "the first view went with the second");
}

#[test]
fn a_stream_that_names_its_terminal_again_is_ended_invalid_argument() {
    let dir = test_dir("catchup-restart");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let app = connect(&dir, ClientKind::App);
    let handle = app.open("echoer", &cwd, &ECHOER, false).0.handle;
    let mut shown = ByHand::attach(&dir, &app, &handle);
    shown.typed.unbounded_send(start(&handle)).unwrap();
    let ended = loop {
        match shown.received() {
            Ok(Some(_)) => {}
            ended => break ended,
        }
    };
    match ended {
        Err(status) => assert_eq!(status.code(), tonic::Code::InvalidArgument, "{status}"),
        Ok(_) => panic!("the stream ended without an error"),
    }
}
