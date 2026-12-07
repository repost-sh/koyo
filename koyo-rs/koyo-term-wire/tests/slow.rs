//! A peer that stops reading, as one at the end of a stalled link does (`docs/remote.md` 6.8):
//! no caller waits on it, and the connection ends once a write has waited `WRITE_LIMIT` with
//! none of it taken, its requests failing with it rather than waiting their own time out.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::time::Instant;

use koyo_term_wire::client::{REQUEST_TIMEOUT, WRITE_LIMIT, inbox};
use koyo_term_wire::{
    Actor, ClientError, ClientKind, Connection, Decoder, Hello, Message, PROTOCOL, RequestBody,
    Welcome,
};

/// The peer's end, once it has welcomed the client and stopped reading.
fn stalled(mut theirs: UnixStream) -> UnixStream {
    let mut decoder = Decoder::new();
    let mut buf = vec![0; 4096];
    while decoder.next_frame().unwrap().is_none() {
        let n = theirs.read(&mut buf).unwrap();
        assert!(n > 0, "closed before the hello");
        decoder.feed(&buf[..n]);
    }
    let welcome = Welcome {
        protocol: PROTOCOL,
        release: "0".into(),
        daemon_version: "0".into(),
        client_id: 1,
        actor: Actor::system(),
        features: Vec::new(),
    };
    let mut out = Vec::new();
    Message::Welcome(welcome).encode(&mut out).unwrap();
    theirs.write_all(&out).unwrap();
    theirs
}

#[test]
fn a_peer_that_stops_reading_ends_the_connection_and_fails_its_requests() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let peer = std::thread::spawn(move || stalled(theirs));
    let hello = Hello::new(ClientKind::App, "slow tests", "0");
    let (tx, _inbox) = inbox();
    let (connection, _) = Connection::over(ours, &hello, tx).unwrap();
    let _held = peer.join().unwrap();

    let (done, finished) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let began = Instant::now();
        let typed = vec![b'x'; 64 * 1024];
        for _ in 0..256 {
            if connection.input(0, &typed).is_err() {
                break;
            }
        }
        let queued = began.elapsed();
        let asked = connection.request(RequestBody::ListWorktrees);
        let _ = done.send((queued, asked, began.elapsed(), connection.is_closed()));
    });
    let (queued, asked, ended, closed) = finished
        .recv_timeout(REQUEST_TIMEOUT * 2)
        .expect("a caller waited on the peer");
    assert!(queued < WRITE_LIMIT, "typing waited {queued:?}");
    assert!(matches!(asked, Err(ClientError::Closed)), "{asked:?}");
    assert!(ended < REQUEST_TIMEOUT, "the request waited {ended:?}");
    assert!(closed);
}
