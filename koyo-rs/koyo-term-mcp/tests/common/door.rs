//! A stand-in for a container's door: the agent host's socket for one container, answering
//! `hello` and the two pipes as the host does (`koyo-js/koyo-agent-host/src/containers.ts`),
//! and joining a pipe it answers to the app's stand-in on its control socket or to a stand-in
//! terminal daemon.
//! It tells the test each pipe it was asked for, and can end the window pipes it joined, as the
//! host does when another window comes to act. Nothing here is the agent host's own code.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use futures::StreamExt as _;
use koyo_agent_wire::protocol::wire::PROTOCOL;
use koyo_daemon::DaemonDir;
use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::{TerminalService, TerminalServiceServer};
use koyo_rpc::Origin;
use koyo_term_control::{Actor, Welcome};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tonic::codegen::BoxStream;
use tonic::service::Routes;
use tonic::{Request, Response, Status, Streaming};

use super::HEARING;

/// What the door does with a `pipe.window`.
#[derive(Clone)]
pub enum Window {
    /// Joins it to the app whose control folder this is, as an acting window's app dials back.
    Acting(DaemonDir),
    /// Refuses it with this `{ code, message, retryable }`, as the host does with no window, or
    /// the app does.
    Refused(Value),
}

/// What the door is: a container's socket, or the host's own, which refuses every pipe.
#[derive(Clone)]
pub enum Kind {
    Container {
        window: Window,
        terminals: PathBuf,
    },
    Own,
}

/// A door listening on its socket until dropped.
pub struct StandInDoor {
    path: PathBuf,
    asked: Receiver<Value>,
    windows: Arc<Mutex<Vec<UnixStream>>>,
}

impl StandInDoor {
    /// Listens at `path` as `kind` says.
    ///
    /// # Panics
    /// When the socket can't be bound.
    pub fn start(path: &Path, kind: Kind) -> StandInDoor {
        let listener = UnixListener::bind(path).unwrap();
        let (tell, asked) = crossbeam_channel::unbounded();
        let windows: Arc<Mutex<Vec<UnixStream>>> = Arc::default();
        let joined = Arc::clone(&windows);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let (kind, tell, joined) = (kind.clone(), tell.clone(), Arc::clone(&joined));
                std::thread::spawn(move || answer(stream, &kind, &tell, &joined));
            }
        });
        StandInDoor {
            path: path.to_owned(),
            asked,
            windows,
        }
    }

    /// Where it listens.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The next pipe it was asked for: `{ method, params }`.
    ///
    /// # Panics
    /// When none is asked for within [`HEARING`].
    pub fn next(&self) -> Value {
        self.asked.recv_timeout(HEARING).unwrap()
    }

    /// Whether no pipe was asked for that the test hasn't read.
    pub fn asked_nothing(&self) -> bool {
        self.asked.is_empty()
    }

    /// Ends every window pipe it joined, both its ends.
    pub fn end_windows(&self) {
        for stream in self.windows.lock().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for StandInDoor {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Reads a request line, as `{ id, method, params }`.
fn request(reader: &mut BufReader<UnixStream>) -> Option<Value> {
    let mut line = String::new();
    reader.read_line(&mut line).ok().filter(|read| *read > 0)?;
    serde_json::from_str(&line).ok()
}

fn reply(stream: &mut UnixStream, line: &Value) {
    let _ = stream.write_all(format!("{line}\n").as_bytes());
}

fn answer(stream: UnixStream, kind: &Kind, tell: &Sender<Value>, windows: &Mutex<Vec<UnixStream>>) {
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    let Some(hello) = request(&mut reader) else { return };
    let release = &hello["params"]["release"];
    let met = json!({ "protocol": PROTOCOL, "release": release, "version": 1, "pid": 1, "busy": false });
    reply(&mut writer, &json!({ "id": hello["id"], "result": met }));
    let Some(asked) = request(&mut reader) else { return };
    let (id, method) = (asked["id"].clone(), asked["method"].clone());
    let _ = tell.send(json!({ "method": method, "params": asked["params"] }));
    let target = match (kind, method.as_str()) {
        (Kind::Container { window, .. }, Some("pipe.window")) => match window {
            Window::Acting(folder) => koyo_daemon::connect(&folder.socket()).ok(),
            Window::Refused(error) => {
                reply(&mut writer, &json!({ "id": id, "error": error }));
                return;
            }
        },
        (Kind::Container { terminals, .. }, Some("pipe.terminals")) => {
            UnixStream::connect(terminals).ok()
        }
        _ => {
            let words = "A pipe is opened on a container's socket, never on the host's own.";
            let error = json!({ "code": "not_allowed", "message": words });
            reply(&mut writer, &json!({ "id": id, "error": error }));
            return;
        }
    };
    let Some(mut target) = target else {
        let error = json!({ "code": "internal", "message": "nothing answers there" });
        reply(&mut writer, &json!({ "id": id, "error": error }));
        return;
    };
    let _ = target.write_all(reader.buffer());
    reply(&mut writer, &json!({ "id": id, "result": {} }));
    if method == "pipe.window" {
        let mut joined = windows.lock();
        joined.push(writer.try_clone().unwrap());
        joined.push(target.try_clone().unwrap());
    }
    let (mut from, mut to) = (target.try_clone().unwrap(), writer);
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut from, &mut to);
        let _ = to.shutdown(Shutdown::Both);
    });
    let mut client = reader.into_inner();
    let _ = std::io::copy(&mut client, &mut target);
    let _ = target.shutdown(Shutdown::Both);
}

/// A stand-in terminal daemon: the generated service on its own socket, each connection served
/// as the daemon serves its container door's. It welcomes every session, tells the test each
/// hello, and answers every list with none and anything else with nothing it has.
pub struct FakeTerminals {
    path: PathBuf,
    hellos: Receiver<koyo_term_control::Hello>,
}

impl FakeTerminals {
    /// Listens at `path`.
    ///
    /// # Panics
    /// When the socket can't be bound, or the runtime that serves it can't start.
    pub fn start(path: &Path) -> FakeTerminals {
        let listener = UnixListener::bind(path).unwrap();
        let (tell, hellos) = crossbeam_channel::unbounded();
        let (accepted, incoming) = koyo_rpc::serve::accepted();
        let routes = move |_: &Origin| Routes::new(TerminalServiceServer::new(Stand { tell: tell.clone() }));
        let serving = koyo_rpc::serve::serve(incoming, routes, std::future::pending());
        koyo_rpc::runtime().unwrap().spawn(serving);
        std::thread::spawn(move || accepted.hand_every(&listener, &Origin::Door("c-1".into())));
        FakeTerminals {
            path: path.to_owned(),
            hellos,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The hello of the next session.
    ///
    /// # Panics
    /// When none comes within [`HEARING`].
    pub fn next_hello(&self) -> koyo_term_control::Hello {
        self.hellos.recv_timeout(HEARING).unwrap()
    }

    /// Whether no session said hello that the test hasn't read.
    pub fn heard_nothing(&self) -> bool {
        self.hellos.is_empty()
    }
}

struct Stand {
    tell: Sender<koyo_term_control::Hello>,
}

type Answer<T> = Result<Response<T>, Status>;

fn nothing<T>() -> Answer<T> {
    Err(Status::not_found("the stand-in daemon has no terminals"))
}

#[tonic::async_trait]
impl TerminalService for Stand {
    type WatchStream = BoxStream<pb::WatchResponse>;
    type AttachStream = BoxStream<pb::AttachResponse>;

    async fn watch(&self, request: Request<pb::WatchRequest>) -> Answer<Self::WatchStream> {
        let hello = koyo_term_control::Hello::try_from(request.into_inner()).unwrap();
        let _ = self.tell.send(hello);
        let first = pb::WatchResponse::from(&Welcome {
            session: "1".into(),
            actor: Actor::system(),
            release: "0".into(),
            daemon_version: 0,
        });
        let stream = futures::stream::once(async { Ok(first) }).chain(futures::stream::pending());
        Ok(Response::new(Box::pin(stream)))
    }

    async fn list_worktrees(
        &self,
        _: Request<pb::ListWorktreesRequest>,
    ) -> Answer<pb::ListWorktreesResponse> {
        Ok(Response::new(pb::ListWorktreesResponse::default()))
    }

    async fn list_terminals(
        &self,
        _: Request<pb::ListTerminalsRequest>,
    ) -> Answer<pb::ListTerminalsResponse> {
        Ok(Response::new(pb::ListTerminalsResponse::default()))
    }

    async fn attach(&self, _: Request<Streaming<pb::AttachRequest>>) -> Answer<Self::AttachStream> {
        nothing()
    }

    async fn open(&self, _: Request<pb::OpenRequest>) -> Answer<pb::OpenResponse> {
        nothing()
    }

    async fn pin(&self, _: Request<pb::PinRequest>) -> Answer<pb::PinResponse> {
        nothing()
    }

    async fn rename(&self, _: Request<pb::RenameRequest>) -> Answer<pb::RenameResponse> {
        nothing()
    }

    async fn signal(&self, _: Request<pb::SignalRequest>) -> Answer<pb::SignalResponse> {
        nothing()
    }

    async fn close(&self, _: Request<pb::CloseRequest>) -> Answer<pb::CloseResponse> {
        nothing()
    }

    async fn claim(&self, _: Request<pb::ClaimRequest>) -> Answer<pb::ClaimResponse> {
        nothing()
    }

    async fn release(&self, _: Request<pb::ReleaseRequest>) -> Answer<pb::ReleaseResponse> {
        nothing()
    }

    async fn renew(&self, _: Request<pb::RenewRequest>) -> Answer<pb::RenewResponse> {
        nothing()
    }

    async fn send(&self, _: Request<pb::SendRequest>) -> Answer<pb::SendResponse> {
        nothing()
    }

    async fn read_screen(
        &self,
        _: Request<pb::ReadScreenRequest>,
    ) -> Answer<pb::ReadScreenResponse> {
        nothing()
    }

    async fn read_stream(
        &self,
        _: Request<pb::ReadStreamRequest>,
    ) -> Answer<pb::ReadStreamResponse> {
        nothing()
    }

    async fn set_theme(&self, _: Request<pb::SetThemeRequest>) -> Answer<pb::SetThemeResponse> {
        nothing()
    }

    async fn read_log(&self, _: Request<pb::ReadLogRequest>) -> Answer<pb::ReadLogResponse> {
        nothing()
    }

    async fn read_screenshot(
        &self,
        _: Request<pb::ReadScreenshotRequest>,
    ) -> Answer<pb::ReadScreenshotResponse> {
        nothing()
    }

    async fn get_diagnostics(
        &self,
        _: Request<pb::GetDiagnosticsRequest>,
    ) -> Answer<pb::GetDiagnosticsResponse> {
        nothing()
    }

    async fn shutdown(&self, _: Request<pb::ShutdownRequest>) -> Answer<pb::ShutdownResponse> {
        nothing()
    }
}
