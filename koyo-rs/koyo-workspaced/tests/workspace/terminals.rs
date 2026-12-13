//! A stand-in for the host's terminal daemon, listening where the service is told it does: it
//! welcomes every client, lists the terminals a test has it run by their worktree, and closes
//! one when asked, remembering which; or, as a test has it, refuses to, or holds the asking
//! until the test lets it go on. It runs no program. The move tests of `koyo-host` share it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use koyo_term_control::{
    Account, Actor, ActorKind, Control, Decoder, ErrorCode, Handle, Message, NameFrom, Outcome,
    PROTOCOL, ProtocolError, Request, RequestBody, Response, ResponseBody, Selector, Size, Status,
    TerminalRecord, TerminalSummary, Welcome, WorktreeRef,
};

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
        let serving = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let state = Arc::clone(&serving);
                std::thread::spawn(move || serve(stream, &state));
            }
        });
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

/// Answers one client until it hangs up.
fn serve(mut stream: UnixStream, state: &State) {
    let mut decoder = Decoder::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        while let Some(frame) = decoder.next_frame().unwrap() {
            let answer = match Message::decode(frame).unwrap() {
                Message::Hello(_) => Message::Welcome(welcome()),
                Message::Request(Request { req, body }) => Message::Response(Response {
                    req,
                    outcome: answer(body, state),
                }),
                other => panic!("the stand-in wasn't sent {other:?}"),
            };
            let mut out = Vec::new();
            answer.encode(&mut out).unwrap();
            if stream.write_all(&out).is_err() {
                return;
            }
        }
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => decoder.feed(&buffer[..read]),
        }
    }
}

fn answer(body: RequestBody, state: &State) -> Outcome {
    match body {
        RequestBody::ListTerminals {
            worktree: Some(Selector::Path(path)),
            status: None,
        } => Outcome::Ok(ResponseBody::Terminals {
            terminals: (state.running.lock().unwrap().iter())
                .filter(|record| {
                    record
                        .worktree
                        .as_ref()
                        .is_some_and(|tree| tree.path == path)
                })
                .map(|record| TerminalSummary {
                    record: record.clone(),
                    preview: String::new(),
                })
                .collect(),
        }),
        RequestBody::Close {
            handle,
            force: true,
        } => close(&handle, state),
        other => panic!("the stand-in wasn't asked {other:?}"),
    }
}

/// Closes the terminal `handle`, as the stand-in is to.
fn close(handle: &Handle, state: &State) -> Outcome {
    let name = |running: &[TerminalRecord]| {
        let record = running.iter().find(|record| record.handle == *handle);
        record.unwrap().name.clone()
    };
    let go = match &*state.closing.lock().unwrap() {
        Closing::Close => None,
        Closing::Refuse => {
            let refused = ProtocolError::new(ErrorCode::PersonHasControl, "the person has it");
            return Outcome::Err(refused);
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
    Outcome::Ok(ResponseBody::Done)
}

fn welcome() -> Welcome {
    Welcome {
        protocol: PROTOCOL,
        release: "1.0.0".into(),
        daemon_version: "1".into(),
        client_id: 1,
        actor: human(),
        features: Vec::new(),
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
        held: false,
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
        status: Status::Idle,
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
