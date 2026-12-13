//! A stand-in for the host's terminal daemon, which a test that runs processes starts where the
//! service is told it listens, serving `koyo.term.v1.TerminalService` as the daemon does: it
//! welcomes a client, and keeps each open it's asked, beside the kind of client whose session
//! asked, running the terminal it names unless one by that name runs, which it leaves as it is.
//! It runs no program, and refuses every other call. Restarted, it ends every terminal and every
//! connection, as the daemon's restart does, and listens on.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::{TerminalService, TerminalServiceServer};
use koyo_rpc::Origin;
use koyo_term_control::client::SESSION_HEADER;
use koyo_term_control::{
    Account, Actor, ClientKind, Control, Handle, Hello, NameFrom, Naming, OpenRequest, Place,
    Selector, Size, Status, TerminalRecord, Welcome,
};
use parking_lot::{Condvar, Mutex};
use tokio_stream::StreamExt as _;
use tonic::codegen::BoxStream;
use tonic::{Request, Response, Streaming};

use super::WAIT;

/// The stand-in.
pub(super) struct TerminalDaemon {
    state: Arc<State>,
}

/// What the stand-in was asked and runs.
#[derive(Default)]
pub(super) struct Opens {
    /// Each open asked, in order, beside the kind of client that asked.
    pub asked: Vec<(ClientKind, OpenRequest)>,
    /// The terminals that run, by name.
    pub running: BTreeSet<String>,
}

#[derive(Default)]
struct State {
    opens: Mutex<Opens>,
    changed: Condvar,
    connections: Mutex<Vec<UnixStream>>,
    /// The kind of client of each session, by the name its welcome gave it.
    sessions: Mutex<HashMap<String, ClientKind>>,
}

impl TerminalDaemon {
    /// The stand-in listening at `socket`.
    pub(super) fn start(socket: &Path) -> TerminalDaemon {
        let listener = UnixListener::bind(socket).unwrap();
        let state = Arc::new(State::default());
        let (accepted, incoming) = koyo_rpc::serve::accepted();
        let service = TerminalServiceServer::new(Serving(Arc::clone(&state)));
        koyo_rpc::runtime().unwrap().spawn(
            koyo_rpc::serve::server()
                .add_service(service)
                .serve_with_incoming(incoming),
        );
        let serving = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                serving.connections.lock().push(stream.try_clone().unwrap());
                if accepted.hand(stream, Origin::Here).is_err() {
                    return;
                }
            }
        });
        TerminalDaemon { state }
    }

    /// What was asked, once `holds` holds of what was asked and runs, which is `what`.
    pub(super) fn until(
        &self,
        what: &str,
        holds: impl Fn(&Opens) -> bool,
    ) -> Vec<(ClientKind, OpenRequest)> {
        let deadline = Instant::now() + WAIT;
        let mut opens = self.state.opens.lock();
        while !holds(&opens) {
            let waited = self.state.changed.wait_until(&mut opens, deadline);
            assert!(!waited.timed_out(), "{what} never happened: {:?}", opens.running);
        }
        opens.asked.clone()
    }

    /// Ends every terminal and every connection, as the daemon's restart does.
    pub(super) fn restart(&self) {
        self.state.opens.lock().running.clear();
        for connection in self.state.connections.lock().drain(..) {
            let _ = connection.shutdown(Shutdown::Both);
        }
        self.state.changed.notify_all();
    }
}

/// The stand-in as the server serves it.
struct Serving(Arc<State>);

type Answer<T> = Result<Response<T>, tonic::Status>;

#[tonic::async_trait]
impl TerminalService for Serving {
    type WatchStream = BoxStream<pb::WatchResponse>;
    type AttachStream = tokio_stream::Empty<Result<pb::AttachResponse, tonic::Status>>;

    /// A session's events: its welcome, then nothing for as long as the client keeps it.
    async fn watch(&self, request: Request<pb::WatchRequest>) -> Answer<Self::WatchStream> {
        let hello = Hello::try_from(request.into_inner())?;
        let mut sessions = self.0.sessions.lock();
        let session = format!("{:x}", sessions.len() + 1);
        sessions.insert(session.clone(), hello.kind);
        let welcome = pb::WatchResponse::from(&welcome(session));
        let events = tokio_stream::once(Ok(welcome)).chain(tokio_stream::pending());
        Ok(Response::new(Box::pin(events)))
    }

    async fn open(&self, request: Request<pb::OpenRequest>) -> Answer<pb::OpenResponse> {
        let session = (request.metadata().get(SESSION_HEADER))
            .and_then(|named| named.to_str().ok())
            .and_then(|named| self.0.sessions.lock().get(named).copied());
        let Some(kind) = session else {
            return Err(tonic::Status::failed_precondition("no such session"));
        };
        let open = OpenRequest::try_from(request.into_inner())?;
        let (terminal, existed) = opened(&self.0, kind, open)?;
        Ok(Response::new(pb::OpenResponse {
            terminal: Some(terminal.into()),
            existed,
        }))
    }

    async fn attach(
        &self,
        _: Request<Streaming<pb::AttachRequest>>,
    ) -> Answer<Self::AttachStream> {
        Err(unasked("Attach"))
    }

    async fn list_worktrees(
        &self,
        _: Request<pb::ListWorktreesRequest>,
    ) -> Answer<pb::ListWorktreesResponse> {
        Err(unasked("ListWorktrees"))
    }

    async fn list_terminals(
        &self,
        _: Request<pb::ListTerminalsRequest>,
    ) -> Answer<pb::ListTerminalsResponse> {
        Err(unasked("ListTerminals"))
    }

    async fn pin(&self, _: Request<pb::PinRequest>) -> Answer<pb::PinResponse> {
        Err(unasked("Pin"))
    }

    async fn rename(&self, _: Request<pb::RenameRequest>) -> Answer<pb::RenameResponse> {
        Err(unasked("Rename"))
    }

    async fn signal(&self, _: Request<pb::SignalRequest>) -> Answer<pb::SignalResponse> {
        Err(unasked("Signal"))
    }

    async fn close(&self, _: Request<pb::CloseRequest>) -> Answer<pb::CloseResponse> {
        Err(unasked("Close"))
    }

    async fn claim(&self, _: Request<pb::ClaimRequest>) -> Answer<pb::ClaimResponse> {
        Err(unasked("Claim"))
    }

    async fn release(&self, _: Request<pb::ReleaseRequest>) -> Answer<pb::ReleaseResponse> {
        Err(unasked("Release"))
    }

    async fn renew(&self, _: Request<pb::RenewRequest>) -> Answer<pb::RenewResponse> {
        Err(unasked("Renew"))
    }

    async fn send(&self, _: Request<pb::SendRequest>) -> Answer<pb::SendResponse> {
        Err(unasked("Send"))
    }

    async fn read_screen(
        &self,
        _: Request<pb::ReadScreenRequest>,
    ) -> Answer<pb::ReadScreenResponse> {
        Err(unasked("ReadScreen"))
    }

    async fn read_stream(
        &self,
        _: Request<pb::ReadStreamRequest>,
    ) -> Answer<pb::ReadStreamResponse> {
        Err(unasked("ReadStream"))
    }

    async fn set_theme(&self, _: Request<pb::SetThemeRequest>) -> Answer<pb::SetThemeResponse> {
        Err(unasked("SetTheme"))
    }

    async fn read_log(&self, _: Request<pb::ReadLogRequest>) -> Answer<pb::ReadLogResponse> {
        Err(unasked("ReadLog"))
    }

    async fn read_screenshot(
        &self,
        _: Request<pb::ReadScreenshotRequest>,
    ) -> Answer<pb::ReadScreenshotResponse> {
        Err(unasked("ReadScreenshot"))
    }

    async fn get_diagnostics(
        &self,
        _: Request<pb::GetDiagnosticsRequest>,
    ) -> Answer<pb::GetDiagnosticsResponse> {
        Err(unasked("GetDiagnostics"))
    }

    async fn shutdown(&self, _: Request<pb::ShutdownRequest>) -> Answer<pb::ShutdownResponse> {
        Err(unasked("Shutdown"))
    }
}

/// What the stand-in says of a call it wasn't to be asked.
fn unasked(call: &str) -> tonic::Status {
    tonic::Status::internal(format!("the terminal daemon wasn't to be asked {call}"))
}

/// Keeps `open`, which a client of `kind` asked, and runs its terminal unless one by its name
/// runs: the stand-in's answer, the terminal and whether it was there already.
fn opened(
    state: &State,
    kind: ClientKind,
    open: OpenRequest,
) -> Result<(TerminalRecord, bool), tonic::Status> {
    let terminal = record(&open)?;
    let mut opens = state.opens.lock();
    let named = |(_, asked): &(ClientKind, OpenRequest)| asked.name == open.name;
    let existed = opens.asked.iter().any(named);
    opens.running.insert(terminal.name.clone());
    opens.asked.push((kind, open));
    state.changed.notify_all();
    Ok((terminal, existed))
}

fn welcome(session: String) -> Welcome {
    Welcome {
        session,
        actor: Actor::system(),
        release: "1.0.0".into(),
        daemon_version: 1,
    }
}

/// The terminal `open` asks for, as the stand-in says it runs.
fn record(open: &OpenRequest) -> Result<TerminalRecord, tonic::Status> {
    let Place::Worktree {
        selector: Selector::Path(cwd),
        ..
    } = &open.place
    else {
        return Err(unasked(&format!("for {:?}", open.place)));
    };
    let Naming::Exactly(name) = &open.name else {
        return Err(unasked(&format!("for {:?}", open.name)));
    };
    Ok(TerminalRecord {
        handle: Handle(format!("term_{name}")),
        worktree: None,
        name: name.clone(),
        title: None,
        cwd: cwd.clone(),
        runs_in: cwd.clone(),
        command: Vec::new(),
        env: BTreeMap::new(),
        account: Account::InUse,
        size: Size::cells(80, 24),
        labels: BTreeSet::new(),
        created_ms: 0,
        created_by: Actor::system(),
        incarnation: 1,
        pid: Some(1),
        exit: None,
        status: Status::Unknown,
        status_reason: String::new(),
        last_exit: None,
        progress: None,
        control: Control::default(),
        attached_clients: 0,
        last_output_ms: 0,
        pinned: None,
        chat: None,
        name_from: NameFrom::Given,
    })
}
