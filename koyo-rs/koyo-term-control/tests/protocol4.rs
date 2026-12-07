//! A daemon of protocol 4, as one still runs when the app is updated past it: it reads
//! today's hello whole, and refuses it as it refused any other protocol's, saying nothing of
//! what it speaks; the app takes that refusal from its own daemon as another build's, which
//! it restarts (`docs/remote.md` 5.5). The shapes below are protocol 4's, frozen as its
//! daemon reads and writes them.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

use std::io::{Read as _, Write as _};
use std::path::PathBuf;

use koyo_term_control::client::inbox;
use koyo_term_control::message::{decode_cbor, encode_cbor};
use koyo_term_control::{
    ClientError, ClientKind, DaemonCommand, Decoder, Frame, FrameError, FrameKind, Hello, Message,
    OwnDaemon, PROTOCOL, TermDir,
};
use serde::{Deserialize, Serialize};

/// Protocol 4's hello.
#[derive(Debug, PartialEq, Eq, Deserialize)]
struct Hello4 {
    protocol: u32,
    client: ClientInfo4,
    auth: Auth4,
    capabilities: Vec<String>,
    cwd: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct ClientInfo4 {
    kind: ClientKind4,
    name: String,
    version: String,
    pid: u32,
    session: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ClientKind4 {
    App,
    Relay,
    Mobile,
    Cli,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Auth4 {
    None,
    Token(serde_bytes::ByteBuf),
}

/// Protocol 4's refusal of a hello: the answer to request 0.
#[derive(Serialize)]
struct Response4 {
    req: u32,
    outcome: Outcome4,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome4 {
    Err(ProtocolError4),
}

#[derive(Serialize)]
struct ProtocolError4 {
    code: ErrorCode4,
    message: String,
    retryable: bool,
    /// Never set in a refusal of a hello, so its encoding is the same whatever it would hold.
    details: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum ErrorCode4 {
    DaemonVersionMismatch,
}

/// The release the app says it's of.
const RELEASE: &str = "1.8.0";

/// What protocol 4's daemon reads of a hello.
fn read_by_4(hello: &Frame) -> Result<Hello4, FrameError> {
    assert_eq!(hello.kind, FrameKind::Hello);
    decode_cbor(hello.kind, &hello.payload)
}

#[test]
fn a_daemon_of_protocol_4_reads_todays_hello_and_its_release() {
    let hello = Hello {
        cwd: Some("/w/feat-x".into()),
        ..Hello::new(ClientKind::Relay, "claude-code", RELEASE)
    };
    let mut out = Vec::new();
    Message::Hello(hello).encode(&mut out).unwrap();
    let mut decoder = Decoder::new();
    decoder.feed(&out);
    let read = read_by_4(&decoder.next_frame().unwrap().unwrap());
    assert_eq!(
        read,
        Ok(Hello4 {
            protocol: PROTOCOL,
            client: ClientInfo4 {
                kind: ClientKind4::Relay,
                name: "claude-code".into(),
                version: RELEASE.into(),
                pid: std::process::id(),
                session: None,
            },
            auth: Auth4::None,
            capabilities: Vec::new(),
            cwd: Some("/w/feat-x".into()),
        })
    );
}

/// Protocol 4's daemon on `dir`'s socket, for one client: it reads the hello, refuses it as
/// it refused any other protocol's, and hangs up; one it can't read, it hangs up on.
fn daemon_of_4(dir: &TermDir) -> std::thread::JoinHandle<Result<Hello4, FrameError>> {
    let listener = koyo_daemon::bind(&dir.socket()).unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut decoder = Decoder::new();
        let mut buf = vec![0; 4096];
        let frame = loop {
            if let Some(frame) = decoder.next_frame().unwrap() {
                break frame;
            }
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0, "closed before the hello");
            decoder.feed(&buf[..n]);
        };
        let hello = read_by_4(&frame)?;
        let refusal = Response4 {
            req: 0,
            outcome: Outcome4::Err(ProtocolError4 {
                code: ErrorCode4::DaemonVersionMismatch,
                message: format!(
                    "this daemon speaks protocol 4, the client protocol {}",
                    hello.protocol
                ),
                retryable: false,
                details: None,
            }),
        };
        let mut answer = Vec::new();
        encode_cbor(FrameKind::Response, &refusal, &mut answer).unwrap();
        stream.write_all(&answer).unwrap();
        Ok(hello)
    })
}

#[test]
fn the_apps_own_daemon_of_protocol_4_is_another_build() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("protocol-4");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let dir = TermDir::at(&root);
    let daemon = daemon_of_4(&dir);
    let own = OwnDaemon::new(dir, DaemonCommand::binary("/nonexistent/koyo"));
    let (tx, _inbox) = inbox();
    let met = own
        .connection(&Hello::new(ClientKind::App, "koyo", RELEASE), tx)
        .err();
    let read = daemon.join().unwrap();
    assert!(
        matches!(met, Some(ClientError::OtherBuild(_))),
        "{met:?}, the daemon read {read:?}"
    );
}
