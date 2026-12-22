//! The daemon end to end: a real `koyo-termd` in a folder under `target/`, real
//! programs in real PTYs, clients over its socket.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use koyo_term_control::client::{Attachment, Frame};
use koyo_term_control::{
    AttachOptions, ClientError, ClientKind, CloseAfterExit, Connection, Control, DaemonCommand,
    Event, EventKind, Handle, Hello, LogFrom, LogKind, LogRead, OpenRequest, OwnDaemon, Place,
    Program, ProtocolError, ScreenRead, Selector, SendRequest, Size, TermDir, TerminalRecord,
    TerminalSummary, Welcome,
};
use koyo_term_engine::{Engine, TextFormat};

mod accounts;
mod catalog;
mod catchup;
mod chat;
mod closed;
mod control;
mod devices;
mod door;
mod forwarded;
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
mod waits;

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
        cwd,
        snapshot_format: Some(koyo_term_engine::snapshot_format()),
        ..Hello::new(kind, "test", "0")
    }
}

/// A session with a test's daemon: it, the events it hears, and how the daemon welcomed it.
struct Client {
    connection: Arc<Connection>,
    events: Receiver<Event>,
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
        let _ = OwnDaemon::end(&self.0, &hello(ClientKind::App, None));
    }
}

fn connect(dir: &TermDir, kind: ClientKind) -> Client {
    connect_from(dir, kind, None)
}

/// Connects as a client running in `cwd`, which the daemon takes `current` to mean.
fn connect_from(dir: &TermDir, kind: ClientKind, cwd: Option<PathBuf>) -> Client {
    let (connection, events) = own(dir).connection(&hello(kind, cwd)).unwrap();
    let welcome = connection.welcome().clone();
    Client {
        connection,
        events,
        welcome,
    }
}

impl Client {
    fn claim(&self, handle: &Handle) -> Result<Control, ProtocolError> {
        match self.connection.claim(handle) {
            Ok(control) => Ok(control),
            Err(ClientError::Protocol(error)) => Err(error),
            Err(other) => panic!("{other:?}"),
        }
    }

    /// A new terminal of the worktree `cwd` is in, started in `cwd`, running `command`, the
    /// login shell when it's empty.
    fn open(&self, cwd: &Path, command: &[&str]) -> TerminalRecord {
        let place = Place::Worktree {
            selector: Selector::Current,
            cwd: Some(cwd.to_path_buf()),
        };
        let program = Program::argv(command.iter().map(|s| (*s).to_owned()).collect());
        self.opened(&OpenRequest {
            size: Some(Size::cells(60, 12)),
            ..OpenRequest::new(place, program)
        })
    }

    /// The terminal `request` opened.
    fn opened(&self, request: &OpenRequest) -> TerminalRecord {
        self.connection.open(request).unwrap()
    }

    /// The terminal `handle` run again, running `command` from then on, what it ran when it's
    /// empty.
    fn respawn(&self, handle: &Handle, command: &[&str]) -> TerminalRecord {
        let program = Program::argv(command.iter().map(|s| (*s).to_owned()).collect());
        let program = (!command.is_empty()).then_some(program);
        let close_after_exit = CloseAfterExit::Never;
        self.connection
            .respawn(handle, program.as_ref(), close_after_exit)
            .unwrap()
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
        self.connection.read_log(handle, kind, from, 1 << 20).unwrap()
    }

    /// Shows the terminal in a view of 60 by 12, from `since` when given.
    fn attach(&self, handle: &Handle, since: Option<u64>) -> Attachment {
        let size = Some(Size::cells(60, 12));
        (self.connection)
            .attach(handle, AttachOptions::new(size, since))
            .unwrap()
    }

    /// Shows a program that prints `ready`, and waits for it ([`Shows::ready`]).
    fn attach_ready(&self, handle: &Handle) -> Attachment {
        let shown = self.attach(handle, None);
        shown.ready();
        shown
    }

    fn event_until(&self, handle: &Handle, matches: impl Fn(&EventKind) -> bool) -> EventKind {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(event) if event.handle == *handle && matches(&event.kind) => {
                    return event.kind;
                }
                Ok(_) => {}
                Err(timeout) => panic!("no such event within {WAIT:?} ({timeout})"),
            }
        }
    }

    fn list(&self) -> Vec<TerminalSummary> {
        self.connection.list_terminals(None).unwrap()
    }

    /// Presses Enter in the terminal, which ends a program that reads one line.
    fn enter(&self, handle: &Handle) {
        let send = SendRequest {
            handle: handle.clone(),
            text: None,
            paste: None,
            keys: Vec::new(),
            enter: true,
        };
        self.connection.send(&send).unwrap();
    }

    /// The terminal's screen as text, with what's around it.
    fn screen(&self, handle: &Handle) -> ScreenRead {
        self.connection.read_screen(handle).unwrap()
    }
}

/// What a test reads of a terminal it shows.
trait Shows {
    /// Waits for the program to print `ready`: in the snapshot when the program was quicker than
    /// the attach, else in the output after it.
    fn ready(&self);

    /// Output until the text seen so far contains `needle`; the text and the offset just past
    /// the last byte received.
    fn output_until(&self, needle: &str) -> (String, u64);

    /// The next snapshot, decoded to the screen's text.
    fn snapshot_text(&self) -> (u64, String);
}

impl Shows for Attachment {
    fn ready(&self) {
        let (_, screen) = self.snapshot_text();
        if !screen.contains("ready") {
            self.output_until("ready");
        }
    }

    fn output_until(&self, needle: &str) -> (String, u64) {
        let mut text = String::new();
        let mut end = 0;
        let deadline = Instant::now() + WAIT;
        while !text.contains(needle) {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.frames.recv_timeout(left) {
                Ok(Frame::Output(output)) => {
                    end = output.offset + output.bytes.len() as u64;
                    text.push_str(&String::from_utf8_lossy(&output.bytes));
                }
                Ok(_) => {}
                Err(timeout) => panic!("no {needle:?} within {WAIT:?} ({timeout}); saw {text:?}"),
            }
        }
        (text, end)
    }

    fn snapshot_text(&self) -> (u64, String) {
        let mut bytes = Vec::new();
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.frames.recv_timeout(left) {
                Ok(Frame::Snapshot(chunk)) => {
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
                Ok(Frame::Output(_)) => panic!("output before the snapshot"),
                Ok(_) => {}
                Err(timeout) => panic!("no snapshot within {WAIT:?} ({timeout})"),
            }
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
