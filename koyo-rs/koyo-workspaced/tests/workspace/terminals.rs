//! A stand-in for the host's terminal daemon, listening where the service is told it does: it
//! welcomes every client, lists the terminals a test has it run by their worktree, and closes
//! one when asked, remembering which. It runs no program.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use koyo_term_control::{
    Actor, ActorKind, Control, Decoder, Handle, Message, Outcome, PROTOCOL, Request, RequestBody,
    Response, ResponseBody, Selector, Size, Status, TerminalRecord, TerminalSummary, Welcome,
    WorktreeRef,
};

/// The stand-in, and what it runs.
pub struct StandIn {
    running: Arc<Mutex<Vec<TerminalRecord>>>,
    closed: Arc<Mutex<Vec<String>>>,
}

impl StandIn {
    /// A stand-in listening at `socket`.
    pub fn start(socket: &Path) -> StandIn {
        let listener = koyo_daemon::bind(socket).unwrap();
        let running = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(Vec::new()));
        let (serving, closing) = (Arc::clone(&running), Arc::clone(&closed));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let (running, closed) = (Arc::clone(&serving), Arc::clone(&closing));
                std::thread::spawn(move || serve(stream, &running, &closed));
            }
        });
        StandIn { running, closed }
    }

    /// Has a terminal called `name` run in the worktree at `worktree`, of the repository whose
    /// main checkout is `main`.
    pub fn run(&self, name: &str, worktree: &Path, main: &Path) {
        let record = record(name, worktree, main);
        self.running.lock().unwrap().push(record);
    }

    /// The terminals closed, by name, in the order they were.
    pub fn closed(&self) -> Vec<String> {
        self.closed.lock().unwrap().clone()
    }
}

/// Answers one client until it hangs up.
fn serve(mut stream: UnixStream, running: &Mutex<Vec<TerminalRecord>>, closed: &Mutex<Vec<String>>) {
    let mut decoder = Decoder::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        while let Some(frame) = decoder.next_frame().unwrap() {
            let answer = match Message::decode(frame).unwrap() {
                Message::Hello(_) => Message::Welcome(welcome()),
                Message::Request(Request { req, body }) => Message::Response(Response {
                    req,
                    outcome: Outcome::Ok(answer(body, running, closed)),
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

fn answer(
    body: RequestBody,
    running: &Mutex<Vec<TerminalRecord>>,
    closed: &Mutex<Vec<String>>,
) -> ResponseBody {
    let mut running = running.lock().unwrap();
    match body {
        RequestBody::ListTerminals {
            worktree: Some(Selector::Path(path)),
            status: None,
        } => ResponseBody::Terminals {
            terminals: (running.iter())
                .filter(|record| record.worktree.as_ref().is_some_and(|tree| tree.path == path))
                .map(|record| TerminalSummary {
                    record: record.clone(),
                    preview: String::new(),
                })
                .collect(),
        },
        RequestBody::Close {
            handle,
            force: true,
        } => {
            let at = running.iter().position(|record| record.handle == handle).unwrap();
            closed.lock().unwrap().push(running.remove(at).name);
            ResponseBody::Done
        }
        other => panic!("the stand-in wasn't asked {other:?}"),
    }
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
        handle: Handle(format!("term_{name}")),
        worktree: Some(WorktreeRef {
            path: worktree.to_owned(),
            repo_main: main.to_owned(),
            branch: None,
        }),
        name: name.to_owned(),
        title: None,
        cwd: PathBuf::from(worktree),
        command: Vec::new(),
        env: BTreeMap::default(),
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
    }
}
