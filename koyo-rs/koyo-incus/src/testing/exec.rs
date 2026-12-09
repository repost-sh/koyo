//! The stand-in's execs, as Incus runs them: an operation whose websockets the client joins, a
//! ping on each as it joins, and a [`Program`] that runs once all are joined.
//!
//! [`Program::Echo`] writes back what it reads, to its standard output or its terminal; it says
//! "to stderr" on its standard error; it exits with its status once its standard input ends,
//! or on a ^D in its terminal. [`Program::Exits`] writes its output and exits at once. A signal
//! on the control socket ends either with 128 and the signal; the control socket closing first
//! kills it (137). [`Program::Missing`] exits 127 and [`Program::Unstartable`] never starts, as
//! Incus reports them. [`Program::Real`] is a process of this machine's (`run`), which the
//! control socket's signals, window sizes and closing reach. Every exec of an instance that
//! stops is killed (137), and one whose program hasn't started never starts.
//!
//! Each connection is read by one thread, and written by any through a writer of its own, which
//! sends whole frames.

use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::thread;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::Role;
use tungstenite::protocol::frame::Frame;
use tungstenite::protocol::frame::coding::{Data, OpCode};
use tungstenite::{Message, WebSocket};

use super::run::{self, Real};
use super::{Request, Shared};
use crate::Config;

/// What an exec runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    /// Echoes its input, and exits with `status` once it ends.
    Echo { status: i32 },
    /// Writes `stdout` and `stderr` and exits with `status`, its input unread.
    Exits {
        status: i32,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
    /// A program that isn't there: it exits 127.
    Missing,
    /// A program Incus can't start, in a folder that isn't there.
    Unstartable,
    /// `argv`, run for real on this machine, in the folder `cwd`, with `environment` alone.
    Real {
        argv: Vec<String>,
        environment: Config,
        cwd: PathBuf,
    },
}

impl Program {
    /// The program `argv` names, as this crate's own tests name them: `missing`,
    /// `unstartable`, or any other that echoes and exits with the status its first argument
    /// gives, 0 without one.
    pub fn named(argv: &[String]) -> Program {
        match argv.first().map(String::as_str) {
            Some("missing") => Program::Missing,
            Some("unstartable") => Program::Unstartable,
            _ => Program::Echo {
                status: argv.get(1).and_then(|status| status.parse().ok()).unwrap_or(0),
            },
        }
    }

    /// Exits with `status` at once, saying nothing.
    pub fn exits(status: i32) -> Program {
        Program::Exits {
            status,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }
    }
}

/// An exec a route is asked for: the instance and project it runs in, and what its request
/// says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exec {
    pub project: String,
    pub instance: String,
    pub argv: Vec<String>,
    pub environment: Config,
    pub user: u32,
    pub group: u32,
    pub cwd: String,
}

impl Exec {
    /// The exec `request` asks for, if it asks for one.
    pub fn of(request: &Request) -> Option<Exec> {
        if request.method != "POST" {
            return None;
        }
        let instance = request
            .path()
            .strip_prefix("/1.0/instances/")?
            .strip_suffix("/exec")?;
        let body = request.json();
        Some(Exec {
            project: request.project(),
            instance: instance.to_owned(),
            argv: serde_json::from_value(body["command"].clone()).ok()?,
            environment: serde_json::from_value(body["environment"].clone()).unwrap_or_default(),
            user: body["user"].as_u64().and_then(|user| u32::try_from(user).ok())?,
            group: body["group"].as_u64().and_then(|group| u32::try_from(group).ok())?,
            cwd: body["cwd"].as_str().unwrap_or_default().to_owned(),
        })
    }
}

#[derive(Default)]
pub(super) struct Execs {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

pub(super) struct Session {
    id: String,
    /// The project and instance it runs in, for an instance's exec.
    instance: Option<(String, String)>,
    pub(super) interactive: bool,
    /// Its terminal's size, as the request asked: columns and rows.
    pub(super) size: (u16, u16),
    program: Program,
    /// Each websocket's secret, by its fd: "0", "1", "2", "control".
    secrets: BTreeMap<String, String>,
    conns: Mutex<HashMap<String, Arc<Conn>>>,
    pub(super) progress: Mutex<Progress>,
    /// The process of a [`Program::Real`], once it has started.
    pub(super) real: OnceLock<Arc<Real>>,
}

#[derive(Default)]
pub(super) struct Progress {
    status: Option<i32>,
    /// Whether its instance stopped: a process that starts after is killed at once.
    pub(super) killed: bool,
    /// Whether the client ended a terminal's input, which Incus waits for.
    input_ended: bool,
    completed: bool,
}

pub(super) struct Conn {
    writer: Mutex<UnixStream>,
    reader: Mutex<Option<WebSocket<UnixStream>>>,
}

impl Conn {
    /// Switches `stream` to the websocket `request` asks for, answering its handshake as Incus
    /// does, and pings it, as Incus does once it's joined.
    pub(super) fn accept(request: &Request, mut stream: UnixStream) -> Option<Arc<Conn>> {
        let key = request.header("Sec-WebSocket-Key")?;
        let accepted = derive_accept_key(key.as_bytes());
        let head = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accepted}\r\n\r\n"
        );
        let reading = (stream.write_all(head.as_bytes()))
            .and_then(|()| stream.try_clone())
            .ok()?;
        let conn = Arc::new(Conn {
            writer: Mutex::new(stream),
            reader: Mutex::new(Some(WebSocket::from_raw_socket(reading, Role::Server, None))),
        });
        conn.ping();
        Some(conn)
    }

    /// A ping, as Incus sends one to keep a websocket.
    pub(super) fn ping(&self) {
        self.send(Frame::ping(b"keepalive".to_vec()));
    }

    fn send(&self, frame: Frame) {
        let mut bytes = Vec::new();
        if frame.format(&mut bytes).is_ok() {
            let _ = self.writer.lock().write_all(&bytes);
        }
    }

    pub(super) fn binary(&self, data: &[u8]) {
        self.send(Frame::message(data.to_vec(), OpCode::Data(Data::Binary), true));
    }

    /// A text message: an event, or, empty, Incus's end of a stream ([`barrier`](Conn::barrier)).
    pub(super) fn text(&self, text: &str) {
        let frame = Frame::message(text.as_bytes().to_vec(), OpCode::Data(Data::Text), true);
        self.send(frame);
    }

    /// Incus's end of a stream: an empty text message.
    fn barrier(&self) {
        self.text("");
    }

    pub(super) fn shutdown(&self) {
        let _ = self.writer.lock().shutdown(Shutdown::Both);
    }

    pub(super) fn reader(&self) -> Option<WebSocket<UnixStream>> {
        self.reader.lock().take()
    }
}

impl Execs {
    /// Starts an exec as `request` asks, to run `program`: its operation, running, with a
    /// secret for each websocket.
    pub fn start(&self, shared: &Shared, request: &Request, program: Program) -> Value {
        let body = request.json();
        let interactive = body["interactive"].as_bool().unwrap_or(false);
        let cells = |key: &str| body[key].as_u64().and_then(|cells| u16::try_from(cells).ok());
        let size = (cells("width").unwrap_or(0), cells("height").unwrap_or(0));
        let fds: &[&str] = if interactive {
            &["0", "control"]
        } else {
            &["0", "1", "2", "control"]
        };
        let secrets: BTreeMap<String, String> = fds
            .iter()
            .map(|fd| ((*fd).to_owned(), format!("secret-{fd}")))
            .collect();
        let started = shared.operation(&json!({ "fds": secrets, "interactive": interactive }));
        let id = started["id"].as_str().unwrap_or_default().to_owned();
        let session = Session {
            id: id.clone(),
            instance: Exec::of(request).map(|exec| (exec.project, exec.instance)),
            interactive,
            size,
            program,
            secrets,
            conns: Mutex::new(HashMap::new()),
            progress: Mutex::new(Progress::default()),
            real: OnceLock::new(),
        };
        self.sessions.lock().insert(id, Arc::new(session));
        started
    }

    /// Takes the websocket `request` asks for, and runs the program once all are joined.
    pub fn join(&self, shared: &Arc<Shared>, id: &str, request: &Request, stream: UnixStream) {
        let Some(session) = self.sessions.lock().get(id).cloned() else {
            return;
        };
        let secret = request.query("secret").unwrap_or_default();
        let Some(fd) = (session.secrets.iter())
            .find(|(_, known)| **known == secret)
            .map(|(fd, _)| fd.clone())
        else {
            return;
        };
        let Some(conn) = Conn::accept(request, stream) else {
            return;
        };
        let all_joined = {
            let mut conns = session.conns.lock();
            conns.insert(fd, conn);
            conns.len() == session.secrets.len()
        };
        if all_joined {
            run(shared, &session);
        }
    }

    /// Kills every exec of `project`'s instance `instance` that hasn't ended, as the instance
    /// stops: a process, with `SIGKILL`; a program the stand-in plays, ending it as killed.
    pub fn end(&self, shared: &Arc<Shared>, project: &str, instance: &str) {
        let place = Some((project.to_owned(), instance.to_owned()));
        let ending: Vec<Arc<Session>> = (self.sessions.lock().values())
            .filter(|session| session.instance == place)
            .cloned()
            .collect();
        for session in ending {
            let real = {
                let mut progress = session.progress.lock();
                progress.killed = true;
                session.real.get().cloned()
            };
            match real {
                Some(real) => real.kill(libc::SIGKILL),
                None => finish(shared, &session, 128 + libc::SIGKILL),
            }
        }
    }
}

fn run(shared: &Arc<Shared>, session: &Arc<Session>) {
    if session.progress.lock().status.is_some() {
        return;
    }
    match &session.program {
        Program::Missing => finish(shared, session, 127),
        Program::Unstartable => finish(shared, session, -1),
        Program::Exits {
            status,
            stdout,
            stderr,
        } => {
            take_control(shared, session);
            if let Some(conn) = session.conn(if session.interactive { "0" } else { "1" }) {
                conn.binary(stdout);
            }
            if let Some(conn) = session.conn("2") {
                conn.binary(stderr);
            }
            finish(shared, session, *status);
        }
        Program::Echo { status } => {
            take_control(shared, session);
            if !session.interactive
                && let Some(conn) = session.conn("2")
            {
                conn.binary(b"to stderr\n");
            }
            let (shared, session, status) = (shared.clone(), session.clone(), *status);
            let _ = thread::Builder::new()
                .name("incus-standin-input".to_owned())
                .spawn(move || echo(&shared, &session, status));
        }
        Program::Real {
            argv,
            environment,
            cwd,
        } => run::start(shared, session, argv, environment, cwd),
    }
}

/// Reads the session's control channel, on a thread of its own.
pub(super) fn take_control(shared: &Arc<Shared>, session: &Arc<Session>) {
    let (shared, session) = (shared.clone(), session.clone());
    let _ = thread::Builder::new()
        .name("incus-standin-control".to_owned())
        .spawn(move || control(&shared, &session));
}

impl Session {
    pub(super) fn conn(&self, fd: &str) -> Option<Arc<Conn>> {
        self.conns.lock().get(fd).cloned()
    }
}

/// The control socket: its pongs, signals and window sizes, to its end.
fn control(shared: &Arc<Shared>, session: &Arc<Session>) {
    let Some(mut socket) = session.conn("control").and_then(|conn| conn.reader()) else {
        return;
    };
    loop {
        match socket.read() {
            Ok(Message::Pong(_)) => shared.event("pong control"),
            Ok(Message::Text(text)) => {
                shared.event(format!("control {}", text.as_str()));
                let message: Value = serde_json::from_str(text.as_str()).unwrap_or(Value::Null);
                match message["command"].as_str() {
                    Some("signal") => {
                        let signal = message["signal"].as_i64().unwrap_or(0) as i32;
                        match session.real.get() {
                            Some(real) => real.kill(signal),
                            None => finish(shared, session, 128 + signal),
                        }
                    }
                    Some("window-resize") if session.interactive => {
                        let args = &message["args"];
                        let width = args["width"].as_str().unwrap_or_default();
                        let height = args["height"].as_str().unwrap_or_default();
                        if let Some(real) = session.real.get() {
                            let cells = |cells: &str| cells.parse().unwrap_or(0);
                            real.resize(cells(width), cells(height));
                            shared.event(format!("resized {width}x{height}"));
                        } else if let Some(conn) = session.conn("0") {
                            let said = format!("resized {width}x{height}\r\n");
                            conn.binary(said.as_bytes());
                        }
                    }
                    _ => {}
                }
            }
            Ok(_) => {}
            Err(_) => {
                if session.progress.lock().status.is_none() {
                    shared.event("killed");
                    match session.real.get() {
                        Some(real) => real.kill(libc::SIGKILL),
                        None => finish(shared, session, 137),
                    }
                }
                return;
            }
        }
    }
}

/// An [`Program::Echo`]'s input: echoed back to its output, to its end, or a ^D in its
/// terminal; it exits with `status` then.
fn echo(shared: &Arc<Shared>, session: &Arc<Session>, status: i32) {
    let Some(output) = session.conn(if session.interactive { "0" } else { "1" }) else {
        return;
    };
    input(shared, session, |data| {
        if session.interactive && data.contains(&4) {
            finish(shared, session, status);
        } else {
            output.binary(data);
        }
    });
    if !session.interactive {
        finish(shared, session, status);
    }
}

/// The program's input, each message of it given to `received`, to its end. A terminal's exec
/// is done once its program has ended and its input has.
pub(super) fn input(shared: &Arc<Shared>, session: &Arc<Session>, mut received: impl FnMut(&[u8])) {
    let Some(mut socket) = session.conn("0").and_then(|conn| conn.reader()) else {
        return;
    };
    loop {
        match socket.read() {
            Ok(Message::Binary(data)) => received(&data),
            Ok(Message::Pong(_)) => shared.event("pong 0"),
            Ok(Message::Text(_) | Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
    shared.event("input ended");
    if session.interactive {
        let ready = {
            let mut progress = session.progress.lock();
            progress.input_ended = true;
            progress.status.is_some()
        };
        if ready {
            complete(shared, session);
        }
    }
}

/// The program's end with `status`: its output ends, and its control connection closes, as
/// Incus closes it. The exec is done then, but for a terminal whose input the client hasn't
/// ended yet.
pub(super) fn finish(shared: &Arc<Shared>, session: &Arc<Session>, status: i32) {
    let ready = {
        let mut progress = session.progress.lock();
        if progress.status.is_some() {
            return;
        }
        progress.status = Some(status);
        !session.interactive || progress.input_ended
    };
    shared.event(format!("exited {status}"));
    if status >= 0 {
        let outputs: &[&str] = if session.interactive { &["0"] } else { &["1", "2"] };
        for fd in outputs {
            if let Some(conn) = session.conn(fd) {
                conn.barrier();
            }
        }
    }
    if let Some(control) = session.conn("control") {
        control.shutdown();
    }
    if ready {
        complete(shared, session);
    }
}

/// Ends the exec's operation as Incus renders it, and closes its connections.
fn complete(shared: &Shared, session: &Session) {
    let status = {
        let mut progress = session.progress.lock();
        if progress.completed {
            return;
        }
        progress.completed = true;
        progress.status.unwrap_or(-1)
    };
    let (state, code, err) = match status {
        127 => ("Failure", 400, "Command not found"),
        -1 => ("Failure", 400, "Failed to run: chdir /nowhere: no such file or directory"),
        _ => ("Success", 200, ""),
    };
    let ended = json!({
        "id": session.id, "status": state, "status_code": code, "err": err,
        "metadata": { "return": status },
    });
    shared.end(&session.id, ended);
    for conn in session.conns.lock().values() {
        conn.shutdown();
    }
    shared.event(format!("closed {}", session.id));
}
