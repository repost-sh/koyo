//! A stand-in for the host's terminal daemon, listening where the service is told it does and
//! serving `koyo.term.v1.TerminalService` as the daemon does: it welcomes every client, lists
//! the terminals a test has it run by their worktree, and closes one when asked, remembering
//! which; or, as a test has it, refuses to, or holds the asking until the test lets it go on. It
//! runs no program, and refuses every other call. The move tests of `koyo-host` share it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::{TerminalService, TerminalServiceServer};
use koyo_rpc::Origin;
use koyo_term_control::convert::refusal;
use koyo_term_control::{
    Account, Actor, ActorKind, Control, ErrorCode, Handle, NameFrom, ProtocolError, Selector,
    Size, TerminalRecord, TerminalSummary, Welcome, WorktreeRef,
};
use tokio_stream::StreamExt as _;
use tonic::codegen::BoxStream;
use tonic::{Request, Response, Status, Streaming};

/// The stand-in, and what it runs.
pub struct StandIn {
    state: Arc<State>,
}

/// What the stand-in runs, has closed, and does when asked to close one.
#[derive(Default)]
struct State {
    running: Mutex<Vec<TerminalRecord>>,
    closed: Mutex<Vec<String>>,
    closing: Mutex<Closing>,
}

/// What the stand-in does when asked to close a terminal.
#[derive(Default)]
enum Closing {
    #[default]
    Close,
    /// Refuses, as a daemon that can't.
    Refuse,
    /// Says so on `asked`, then waits for `go` before it closes the terminal.
    Hold {
        asked: Sender<String>,
        go: Arc<Mutex<Receiver<()>>>,
    },
}

/// A close the stand-in holds: each terminal it's asked to close is said on `asked`, and closed
/// once `go` says so.
pub struct Held {
    pub asked: Receiver<String>,
    pub go: Sender<()>,
}

impl StandIn {
    /// A stand-in listening at `socket`.
    pub fn start(socket: &Path) -> StandIn {
        let listener = koyo_daemon::bind(socket).unwrap();
        let state = Arc::new(State::default());
        let (accepted, incoming) = koyo_rpc::serve::accepted();
        let service = TerminalServiceServer::new(Serving(Arc::clone(&state)));
        koyo_rpc::runtime().unwrap().spawn(
            koyo_rpc::serve::server()
                .add_service(service)
                .serve_with_incoming(incoming),
        );
        std::thread::spawn(move || accepted.hand_every(&listener, &Origin::Here));
        StandIn { state }
    }

    /// Has the stand-in refuse to close any terminal from now on.
    pub fn refuse_closing(&self) {
        *self.state.closing.lock().unwrap() = Closing::Refuse;
    }

    /// Has the stand-in hold each close from now on until the test lets it go on.
    pub fn hold_closing(&self) -> Held {
        let (asked, heard) = std::sync::mpsc::channel();
        let (go, waiting) = std::sync::mpsc::channel();
        *self.state.closing.lock().unwrap() = Closing::Hold {
            asked,
            go: Arc::new(Mutex::new(waiting)),
        };
        Held { asked: heard, go }
    }

    /// Has a terminal called `name` run in the worktree at `worktree`, of the repository whose
    /// main checkout is `main`.
    pub fn run(&self, name: &str, worktree: &Path, main: &Path) {
        let record = record(name, worktree, main);
        self.state.running.lock().unwrap().push(record);
    }

    /// The terminals closed, by name, in the order they were.
    pub fn closed(&self) -> Vec<String> {
        self.state.closed.lock().unwrap().clone()
    }
}

/// The stand-in as the server serves it.
struct Serving(Arc<State>);

type Answer<T> = Result<Response<T>, Status>;

#[tonic::async_trait]
impl TerminalService for Serving {
    type WatchStream = BoxStream<pb::WatchResponse>;
    type AttachStream = tokio_stream::Empty<Result<pb::AttachResponse, Status>>;

    /// A session's events: its welcome, then nothing for as long as the client keeps it.
    async fn watch(&self, _: Request<pb::WatchRequest>) -> Answer<Self::WatchStream> {
        let welcome = pb::WatchResponse::from(&welcome());
        let session = tokio_stream::once(Ok(welcome)).chain(tokio_stream::pending());
        Ok(Response::new(Box::pin(session)))
    }

    async fn list_terminals(
        &self,
        request: Request<pb::ListTerminalsRequest>,
    ) -> Answer<pb::ListTerminalsResponse> {
        let list = request.into_inner();
        let worktree = list.worktree.clone().map(Selector::try_from).transpose()?;
        let (Some(Selector::Path(path)), true) = (worktree, list.status.is_empty()) else {
            return Err(unasked(&format!("{list:?}")));
        };
        let terminals = (self.0.running.lock().unwrap().iter())
            .filter(|record| {
                record
                    .worktree
                    .as_ref()
                    .is_some_and(|tree| tree.path == path)
            })
            .map(|record| {
                pb::TerminalSummary::from(TerminalSummary {
                    record: record.clone(),
                    preview: String::new(),
                })
            })
            .collect();
        Ok(Response::new(pb::ListTerminalsResponse { terminals }))
    }

    async fn close(&self, request: Request<pb::CloseRequest>) -> Answer<pb::CloseResponse> {
        let (handle, state) = (Handle(request.into_inner().handle), Arc::clone(&self.0));
        let closed = tokio::task::spawn_blocking(move || close(&handle, &state))
            .await
            .unwrap();
        match closed {
            Ok(()) => Ok(Response::new(pb::CloseResponse {})),
            Err(refused) => Err(refusal(&refused)),
        }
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

    async fn open(&self, _: Request<pb::OpenRequest>) -> Answer<pb::OpenResponse> {
        Err(unasked("Open"))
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
fn unasked(call: &str) -> Status {
    Status::internal(format!("the stand-in wasn't asked {call}"))
}

/// Closes the terminal `handle`, as the stand-in is to.
fn close(handle: &Handle, state: &State) -> Result<(), ProtocolError> {
    let name = |running: &[TerminalRecord]| {
        let record = running.iter().find(|record| record.handle == *handle);
        record.unwrap().name.clone()
    };
    let go = match &*state.closing.lock().unwrap() {
        Closing::Close => None,
        Closing::Refuse => {
            return Err(ProtocolError::new(
                ErrorCode::PersonHasControl,
                "the person has it",
            ));
        }
        Closing::Hold { asked, go } => {
            let _ = asked.send(name(&state.running.lock().unwrap()));
            Some(Arc::clone(go))
        }
    };
    if let Some(go) = go {
        let _ = go.lock().unwrap().recv();
    }
    let mut running = state.running.lock().unwrap();
    let at = running
        .iter()
        .position(|record| record.handle == *handle)
        .unwrap();
    state.closed.lock().unwrap().push(running.remove(at).name);
    Ok(())
}

fn welcome() -> Welcome {
    Welcome {
        session: "1".into(),
        actor: human(),
        release: "1.0.0".into(),
        daemon_version: 1,
    }
}

fn human() -> Actor {
    Actor {
        kind: ActorKind::Human,
        id: "human".into(),
        label: "you".into(),
    }
}

/// A shell called `name` at its prompt in the worktree at `worktree`.
fn record(name: &str, worktree: &Path, main: &Path) -> TerminalRecord {
    TerminalRecord {
        handle: Handle(format!("term_{name}")),
        worktree: Some(WorktreeRef {
            path: worktree.to_owned(),
            repo_main: main.to_owned(),
            branch: None,
        }),
        name: name.to_owned(),
        title: None,
        cwd: PathBuf::from(worktree),
        runs_in: PathBuf::from(worktree),
        command: Vec::new(),
        env: BTreeMap::default(),
        account: Account::InUse,
        size: Size::cells(80, 24),
        labels: BTreeSet::default(),
        created_ms: 0,
        created_by: human(),
        incarnation: 1,
        pid: None,
        exit: None,
        status: koyo_term_control::Status::Idle,
        status_reason: "prompt".into(),
        last_exit: None,
        progress: None,
        control: Control::default(),
        attached_clients: 0,
        last_output_ms: 0,
        pinned: None,
        chat: None,
        name_from: NameFrom::Given,
    }
}
