//! The VT thread against a daemon that only says welcome: the stream is the test's, so what it
//! sends is the program's output, and what the thread makes of it comes out of the slot.

use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedReceiver;
use koyo_term_wire::{
    Actor, ClientKind, Connection, DAEMON_VERSION, Hello, Message, Output, PROTOCOL, Welcome,
};

use super::{Command, Update, Vt};
use crate::client::Stream;

/// How long a frame that's due may take to come.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long a frame that isn't due is waited for.
const AWHILE: Duration = Duration::from_millis(300);

/// A connection to a daemon of the test's own, which says welcome and nothing more.
fn welcomed() -> Arc<Connection> {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    std::thread::spawn(move || {
        let mut hello = [0; 4096];
        let _ = theirs.read(&mut hello).unwrap();
        let welcome = Welcome {
            protocol: PROTOCOL,
            release: "0".into(),
            daemon_version: DAEMON_VERSION.to_string(),
            client_id: 1,
            actor: Actor::system(),
            features: Vec::new(),
        };
        let mut out = Vec::new();
        Message::Welcome(welcome).encode(&mut out).unwrap();
        theirs.write_all(&out).unwrap();
        let _ = theirs.read_to_end(&mut Vec::new());
    });
    let hello = Hello::new(ClientKind::App, "koyo-term tests", "0");
    let (inbox, _) = crossbeam_channel::unbounded();
    Connection::over(ours, &hello, inbox).unwrap().0
}

fn output(offset: u64, text: &'static str) -> Stream {
    Stream::Output(Output {
        index: 0,
        offset,
        bytes: text.into(),
    })
}

/// Whether the thread says a frame waits in the slot within `time`.
fn framed(updates: &mut UnboundedReceiver<Update>, time: Duration) -> bool {
    let until = Instant::now() + time;
    while Instant::now() < until {
        match updates.try_recv() {
            Ok(Update::Frame) => return true,
            Ok(_) => {}
            Err(_) => {
                let _ = crossbeam_channel::after(Duration::from_millis(5)).recv();
            }
        }
    }
    false
}

/// Has the thread take in every command sent before this one.
fn settled(vt: &Vt) {
    let (reply, replied) = crossbeam_channel::bounded(1);
    vt.send(Command::Copy(reply));
    replied.recv_timeout(PATIENCE).unwrap();
}

/// Out of sight, the engine takes the program's output in and no frame is made of it; seen
/// again, a frame with all of it goes out at once.
#[test]
fn out_of_sight_output_is_taken_in_and_framed_once_it_is_seen_again() {
    let (program, stream) = crossbeam_channel::unbounded();
    let (said, mut updates) = futures::channel::mpsc::unbounded();
    let vt = Vt::start("test", 0, welcomed(), stream, said).unwrap();

    program.send(output(0, "first")).unwrap();
    assert!(framed(&mut updates, PATIENCE), "a frame of what came in sight");
    assert!(vt.take_frame().unwrap().text().contains("first"));

    vt.send(Command::Seen(false));
    settled(&vt);
    program.send(output(5, "\r\nsecond")).unwrap();
    program.send(output(13, "\r\nthird")).unwrap();
    assert!(!framed(&mut updates, AWHILE), "a frame made out of sight");

    vt.send(Command::Seen(true));
    assert!(framed(&mut updates, PATIENCE), "no frame once it's seen again");
    let text = vt.take_frame().unwrap().text();
    assert!(
        text.contains("first") && text.contains("second") && text.contains("third"),
        "{text:?}"
    );
}

/// A view that lost its connection keeps its thread: attached again, at another index of
/// another connection, the output that follows carries on in the same engine from where it
/// was, which is where the view attaches again from.
#[test]
fn attached_again_the_engine_carries_on_from_where_it_was() {
    let (program, stream) = crossbeam_channel::unbounded();
    let (said, mut updates) = futures::channel::mpsc::unbounded();
    let vt = Vt::start("test", 0, welcomed(), stream, said).unwrap();
    assert_eq!(vt.offset(), None, "nothing came yet");

    program.send(output(0, "first")).unwrap();
    assert!(
        framed(&mut updates, PATIENCE),
        "a frame of the first output"
    );
    assert!(vt.take_frame().unwrap().text().contains("first"));
    assert_eq!(vt.offset(), Some(5));
    program.send(Stream::Disconnected).unwrap();
    drop(program);

    let (again, stream) = crossbeam_channel::unbounded();
    vt.send(Command::Reattach {
        index: 3,
        connection: welcomed(),
        stream,
    });
    again
        .send(Stream::Output(Output {
            index: 3,
            offset: 5,
            bytes: " second".into(),
        }))
        .unwrap();
    assert!(
        framed(&mut updates, PATIENCE),
        "a frame after attaching again"
    );
    let text = vt.take_frame().unwrap().text();
    assert!(text.contains("first second"), "{text:?}");
    assert_eq!(vt.offset(), Some(12));
}
