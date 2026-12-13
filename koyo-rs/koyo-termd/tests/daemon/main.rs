//! The daemon end to end: a real `koyo-termd` in a folder under `target/`, real
//! programs in real PTYs, clients over its socket. `docs/terminals.md` 13, M1.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use koyo_term_control::{
    AttachMode, ClientError, ClientKind, Connection, Control, DaemonCommand, Decoder, EventKind,
    Handle, Hello, LogFrom, LogKind, LogRead, Message, Naming, OpenRequest, OwnDaemon, Place,
    Program, ProtocolError, RequestBody, ResponseBody, ScreenRead, Selector, Size, TermDir,
    TerminalRecord, TerminalSummary, Welcome,
};
use koyo_term_engine::{Engine, TextFormat};

mod accounts;
mod catalog;
mod catchup;
mod chat;
mod contained;
mod control;
mod devices;
mod host;
mod http;
mod logs;
mod mcp;
mod pin;
mod registry;
mod send;
mod status;
mod theme;
mod upgrade;

const DAEMON: &str = env!("CARGO_BIN_EXE_koyo-termd");
const WAIT: Duration = Duration::from_secs(20);

/// A fresh folder for one test's daemon, under the checkout. A unix socket's path is limited to
/// about a hundred bytes and the checkout's own takes most of them, so the folder goes by a few
/// digits of `name`'s hash, however long the name is.
fn test_dir(name: &str) -> TermDir {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    let root = Path::new(env!("KOYO_TARGET_DIR"))
        .join("tt")
        .join(format!("{:06x}", hasher.finish() & 0xff_ffff));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    TermDir::at(std::fs::canonicalize(&root).unwrap().join("d"))
}

fn hello(kind: ClientKind, cwd: Option<PathBuf>) -> Hello {
    Hello {
        capabilities: vec!["answers_queries".into()],
        cwd,
        ..Hello::new(kind, "test", "0")
    }
}

struct Client {
    connection: Arc<Connection>,
    inbox: Receiver<Message>,
    welcome: Welcome,
}

/// A test's daemon, in `dir`: the `koyo-termd` this crate builds.
fn own(dir: &TermDir) -> OwnDaemon {
    OwnDaemon::new(dir.clone(), DaemonCommand::binary(DAEMON))
}

/// Shuts a test's daemon down when the test ends, passed or failed, so none is left running.
struct StopOnDrop(TermDir);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let _ = OwnDaemon::stop(&self.0, &hello(ClientKind::Cli, None));
    }
}

fn connect(dir: &TermDir, kind: ClientKind) -> Client {
    connect_from(dir, kind, None)
}

/// Connects as a client running in `cwd`, which the daemon takes `current` to mean.
fn connect_from(dir: &TermDir, kind: ClientKind, cwd: Option<PathBuf>) -> Client {
    let (tx, inbox) = koyo_term_control::client::inbox();
    let stream = own(dir).connect().unwrap();
    let (connection, welcome) = Connection::over(stream, &hello(kind, cwd), tx).unwrap();
    Client {
        connection,
        inbox,
        welcome,
    }
}

impl Client {
    fn claim(&self, handle: &Handle, takeover: bool) -> Result<Control, ProtocolError> {
        let request = RequestBody::Claim {
            handle: handle.clone(),
            takeover,
            reason: takeover.then(|| "rerunning tests".to_owned()),
        };
        match self.connection.request(request) {
            Ok(ResponseBody::Control { control }) => Ok(control),
            Err(ClientError::Protocol(error)) => Err(error),
            other => panic!("{other:?}"),
        }
    }

    fn open(
        &self,
        name: &str,
        cwd: &Path,
        command: &[&str],
        respawn: bool,
    ) -> (TerminalRecord, bool) {
        let place = Place::Worktree {
            selector: Selector::Current,
            cwd: Some(cwd.to_path_buf()),
        };
        let program = Program::argv(command.iter().map(|s| (*s).to_owned()).collect());
        self.opened(OpenRequest {
            program: (!command.is_empty()).then_some(program),
            size: Some(Size::cells(60, 12)),
            respawn,
            ..OpenRequest::new(place, Naming::Exactly(name.into()), Program::Shell)
        })
    }

    /// The terminal `request` opened, and whether it existed already.
    fn opened(&self, request: OpenRequest) -> (TerminalRecord, bool) {
        match self.connection.request(RequestBody::Open(request)).unwrap() {
            ResponseBody::Opened { terminal, existed } => (*terminal, existed),
            other => panic!("{other:?}"),
        }
    }

    /// The terminal `handle` as the daemon lists it now.
    fn record(&self, handle: &Handle) -> TerminalRecord {
        (self.list().into_iter())
            .find(|summary| summary.record.handle == *handle)
            .unwrap()
            .record
    }

    /// One of the terminal's logs from `from` on, read through the connection.
    fn log(&self, handle: &Handle, kind: LogKind, from: LogFrom) -> LogRead {
        let read = RequestBody::ReadLog {
            handle: handle.clone(),
            kind,
            from,
            max_bytes: 1 << 20,
        };
        match self.connection.request(read).unwrap() {
            ResponseBody::Log(read) => read,
            other => panic!("{other:?}"),
        }
    }

    fn attach(&self, handle: &Handle, since: Option<u64>) -> (u32, u64) {
        let request = RequestBody::Attach {
            handle: handle.clone(),
            size: Some(Size::cells(60, 12)),
            mode: AttachMode::Control,
            since_offset: since,
        };
        match self.connection.request(request).unwrap() {
            ResponseBody::Attached { index, offset, .. } => (index, offset),
            other => panic!("{other:?}"),
        }
    }

    /// Attaches to a program that prints `ready`, and waits for it ([`Client::ready`]).
    fn attach_ready(&self, handle: &Handle) -> u32 {
        let (index, _) = self.attach(handle, None);
        self.ready(index);
        index
    }

    /// Waits for the program attached on `index` to print `ready`: in the snapshot when the
    /// program was quicker than the attach, else in the output after it.
    fn ready(&self, index: u32) {
        let (_, screen) = self.snapshot_text(index);
        if !screen.contains("ready") {
            self.output_until(index, "ready");
        }
    }

    /// Output on `index` until the text seen so far contains `needle`; the text and the
    /// offset just past the last byte received.
    fn output_until(&self, index: u32, needle: &str) -> (String, u64) {
        let mut text = String::new();
        let mut end = 0;
        let deadline = Instant::now() + WAIT;
        while !text.contains(needle) {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.inbox.recv_timeout(left) {
                Ok(Message::Output(output)) if output.index == index => {
                    end = output.offset + output.bytes.len() as u64;
                    text.push_str(&String::from_utf8_lossy(&output.bytes));
                }
                Ok(_) => {}
                Err(timeout) => panic!("no {needle:?} within {WAIT:?} ({timeout}); saw {text:?}"),
            }
        }
        (text, end)
    }

    /// The next snapshot on `index`, decoded to the screen's text.
    fn snapshot_text(&self, index: u32) -> (u64, String) {
        let mut bytes = Vec::new();
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.inbox.recv_timeout(left) {
                Ok(Message::Snapshot(chunk)) if chunk.index == index => {
                    bytes.extend_from_slice(&chunk.bytes);
                    if chunk.chunk + 1 == chunk.of {
                        let engine = Engine::restore(&bytes).unwrap_or_else(|error| {
                            panic!(
                                "{error:?} restoring {} bytes starting {:?}",
                                bytes.len(),
                                &bytes[..bytes.len().min(8)]
                            )
                        });
                        return (chunk.offset, engine.screen_text(TextFormat::Plain).unwrap());
                    }
                }
                Ok(Message::Output(_)) => panic!("output before the snapshot"),
                Ok(_) => {}
                Err(timeout) => panic!("no snapshot within {WAIT:?} ({timeout})"),
            }
        }
    }

    fn event_until(&self, handle: &Handle, matches: impl Fn(&EventKind) -> bool) -> EventKind {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.inbox.recv_timeout(left) {
                Ok(Message::Event(event)) if event.handle == *handle && matches(&event.kind) => {
                    return event.kind;
                }
                Ok(_) => {}
                Err(timeout) => panic!("no such event within {WAIT:?} ({timeout})"),
            }
        }
    }

    fn list(&self) -> Vec<TerminalSummary> {
        match self
            .connection
            .request(RequestBody::ListTerminals {
                worktree: None,
                status: None,
            })
            .unwrap()
        {
            ResponseBody::Terminals { terminals } => terminals,
            other => panic!("{other:?}"),
        }
    }

    /// The terminal's screen as text, with what's around it.
    fn screen(&self, handle: &Handle) -> ScreenRead {
        let request = RequestBody::ReadScreen {
            handle: handle.clone(),
        };
        match self.connection.request(request).unwrap() {
            ResponseBody::Screen(screen) => *screen,
            other => panic!("not a screen: {other:?}"),
        }
    }
}

/// A program that announces itself and echoes lines back, through sh.
const ECHOER: [&str; 3] = [
    "/bin/sh",
    "-c",
    "printf 'ready\\n'; while read line; do printf 'got:%s\\n' \"$line\"; done",
];

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "{what} didn't happen within {WAIT:?}"
        );
        std::thread::park_timeout(Duration::from_millis(20));
    }
}

/// A connection spoken by hand, frame by frame: one that reads only when a test says, as a client
/// that falls behind, or reads every frame the daemon sends it, answers to requests no client
/// waits on among them.
struct ByHand {
    stream: UnixStream,
    decoder: Decoder,
    buf: Vec<u8>,
}

impl ByHand {
    /// Connects to `dir`'s daemon and says hello, as an app.
    fn connect(dir: &TermDir) -> ByHand {
        let stream = koyo_daemon::connect(&dir.socket()).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut by_hand = ByHand {
            stream,
            decoder: Decoder::new(),
            buf: vec![0; 64 * 1024],
        };
        by_hand.send(&Message::Hello(hello(ClientKind::App, None)));
        assert!(matches!(by_hand.next(), Some(Message::Welcome(_))));
        by_hand
    }

    fn send(&mut self, message: &Message) {
        let mut out = Vec::new();
        message.encode(&mut out).unwrap();
        self.stream.write_all(&out).unwrap();
    }

    /// The next frame, or `None` at the connection's end, which comes in time.
    fn next(&mut self) -> Option<Message> {
        loop {
            if let Some(frame) = self.decoder.next_frame().unwrap() {
                return Some(Message::decode(frame).unwrap());
            }
            match self.stream.read(&mut self.buf) {
                Ok(0) => return None,
                Ok(n) => self.decoder.feed(&self.buf[..n]),
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => return None,
                Err(error) => panic!("reading the connection failed: {error}"),
            }
        }
    }
}
