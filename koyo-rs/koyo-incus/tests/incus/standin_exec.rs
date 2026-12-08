//! The stand-in's execs, as Incus runs them: an operation whose websockets the client joins, a
//! ping on each as it joins, and a program that runs once all are joined.
//!
//! The program is `echo <status>`: what it reads it writes back, to its standard output or its
//! terminal; it says "to stderr" on its standard error; it exits with `<status>` once its
//! standard input ends, or on a ^D in its terminal. A signal on the control socket ends it with
//! 128 and the signal; the control socket closing first kills it (137). `missing` exits 127 and
//! `unstartable` never starts, as Incus reports them.
//!
//! Each connection is read by one thread, and written by any through a writer of its own, which
//! sends whole frames.

use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::thread;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::frame::Frame;
use tungstenite::protocol::frame::coding::{Data, OpCode};
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use super::standin::{Request, Shared};

#[derive(Default)]
pub struct Execs {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

struct Session {
    id: String,
    interactive: bool,
    argv: Vec<String>,
    /// Each websocket's secret, by its fd: "0", "1", "2", "control".
    secrets: BTreeMap<String, String>,
    conns: Mutex<HashMap<String, Arc<Conn>>>,
    progress: Mutex<Progress>,
}

#[derive(Default)]
struct Progress {
    status: Option<i32>,
    /// Whether the client ended a terminal's input, which Incus waits for.
    input_ended: bool,
    completed: bool,
}

struct Conn {
    writer: Mutex<UnixStream>,
    reader: Mutex<Option<WebSocket<UnixStream>>>,
}

impl Conn {
    fn send(&self, frame: Frame) {
        let mut bytes = Vec::new();
        frame.format(&mut bytes).unwrap();
        let _ = self.writer.lock().write_all(&bytes);
    }

    fn binary(&self, data: &[u8]) {
        self.send(Frame::message(data.to_vec(), OpCode::Data(Data::Binary), true));
    }

    /// Incus's end of a stream: an empty text message.
    fn barrier(&self) {
        self.send(Frame::message(Vec::new(), OpCode::Data(Data::Text), true));
    }

    fn shutdown(&self) {
        let _ = self.writer.lock().shutdown(Shutdown::Both);
    }

    fn reader(&self) -> WebSocket<UnixStream> {
        self.reader.lock().take().unwrap()
    }
}

impl Execs {
    /// Starts an exec as `request` asks: its operation, running, with a secret for each websocket.
    pub fn start(&self, shared: &Shared, request: &Request) -> Value {
        let body = request.json();
        let interactive = body["interactive"].as_bool().unwrap();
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
        let id = started["id"].as_str().unwrap().to_owned();
        let argv = serde_json::from_value(body["command"].clone()).unwrap();
        let session = Session {
            id: id.clone(),
            interactive,
            argv,
            secrets,
            conns: Mutex::new(HashMap::new()),
            progress: Mutex::new(Progress::default()),
        };
        self.sessions.lock().insert(id, Arc::new(session));
        started
    }

    /// Takes the websocket `request` asks for, and runs the program once all are joined.
    pub fn join(&self, shared: &Arc<Shared>, id: &str, request: &Request, mut stream: UnixStream) {
        let session = self.sessions.lock()[id].clone();
        let secret = request.target.split("secret=").nth(1).unwrap().split('&').next().unwrap();
        let fd = session
            .secrets
            .iter()
            .find(|(_, known)| *known == secret)
            .map(|(fd, _)| fd.clone())
            .unwrap();
        let key = request.header("Sec-WebSocket-Key").unwrap();
        let accepted = derive_accept_key(key.as_bytes());
        let head = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accepted}\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).unwrap();
        let reading = stream.try_clone().unwrap();
        let conn = Arc::new(Conn {
            writer: Mutex::new(stream),
            reader: Mutex::new(Some(WebSocket::from_raw_socket(reading, Role::Server, None))),
        });
        conn.send(Frame::ping(b"keepalive".to_vec()));
        let all_joined = {
            let mut conns = session.conns.lock();
            conns.insert(fd, conn);
            conns.len() == session.secrets.len()
        };
        if all_joined {
            run(shared, &session);
        }
    }
}

fn run(shared: &Arc<Shared>, session: &Arc<Session>) {
    match session.argv[0].as_str() {
        "missing" => return finish(shared, session, 127),
        "unstartable" => return finish(shared, session, -1),
        _ => {}
    }
    let (shared_control, session_control) = (shared.clone(), session.clone());
    thread::spawn(move || control(&shared_control, &session_control));
    if !session.interactive {
        session.conn("2").binary(b"to stderr\n");
    }
    let (shared, session) = (shared.clone(), session.clone());
    thread::spawn(move || input(&shared, &session));
}

impl Session {
    fn conn(&self, fd: &str) -> Arc<Conn> {
        self.conns.lock()[fd].clone()
    }

    fn status(&self) -> i32 {
        self.argv.get(1).map_or(0, |status| status.parse().unwrap())
    }
}

/// The control socket: its pongs, signals and window sizes, to its end.
fn control(shared: &Arc<Shared>, session: &Arc<Session>) {
    let mut socket = session.conn("control").reader();
    loop {
        match socket.read() {
            Ok(Message::Pong(_)) => shared.event("pong control"),
            Ok(Message::Text(text)) => {
                shared.event(format!("control {}", text.as_str()));
                let message: Value = serde_json::from_str(text.as_str()).unwrap();
                match message["command"].as_str().unwrap() {
                    "signal" => {
                        let signal = message["signal"].as_i64().unwrap() as i32;
                        finish(shared, session, 128 + signal);
                    }
                    "window-resize" if session.interactive => {
                        let args = &message["args"];
                        let said = format!("resized {}x{}\r\n", args["width"].as_str().unwrap(), args["height"].as_str().unwrap());
                        session.conn("0").binary(said.as_bytes());
                    }
                    _ => {}
                }
            }
            Ok(_) => {}
            Err(_) => {
                if session.progress.lock().status.is_none() {
                    shared.event("killed");
                    finish(shared, session, 137);
                }
                return;
            }
        }
    }
}

/// The program's input: echoed back to its output, to its end, or a ^D in its terminal.
fn input(shared: &Arc<Shared>, session: &Arc<Session>) {
    let mut socket = session.conn("0").reader();
    let output = session.conn(if session.interactive { "0" } else { "1" });
    loop {
        match socket.read() {
            Ok(Message::Binary(data)) if session.interactive && data.contains(&4) => {
                finish(shared, session, session.status());
            }
            Ok(Message::Binary(data)) => output.binary(&data),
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
    } else {
        finish(shared, session, session.status());
    }
}

/// The program's end with `status`: its output ends, and its control connection closes, as
/// Incus closes it. The exec is done then, but for a terminal whose input the client hasn't
/// ended yet.
fn finish(shared: &Arc<Shared>, session: &Arc<Session>, status: i32) {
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
            session.conn(fd).barrier();
        }
    }
    if let Some(control) = session.conns.lock().get("control") {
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
        progress.status.unwrap()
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
