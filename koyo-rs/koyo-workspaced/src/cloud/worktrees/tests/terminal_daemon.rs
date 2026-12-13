//! A stand-in for the host's terminal daemon, which a test that runs processes starts where the
//! service is told it listens: it welcomes a client, and keeps each open it's asked, beside the
//! kind of client that asked, running the terminal it names unless one by that name runs, which
//! it leaves as it is. It runs no program. Restarted, it ends every terminal and every
//! connection, as the daemon's restart does, and listens on.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Write as _};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use koyo_term_control::{
    Account, Actor, ClientKind, Control, Decoder, Handle, Message, NameFrom, Naming, OpenRequest,
    Outcome, PROTOCOL, Place, Request, RequestBody, Response, ResponseBody, Selector, Size,
    Status, TerminalRecord, Welcome,
};
use parking_lot::{Condvar, Mutex};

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
}

impl TerminalDaemon {
    /// The stand-in listening at `socket`.
    pub(super) fn start(socket: &Path) -> TerminalDaemon {
        let listener = UnixListener::bind(socket).unwrap();
        let state = Arc::new(State::default());
        let serving = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                serving.connections.lock().push(stream.try_clone().unwrap());
                let state = Arc::clone(&serving);
                std::thread::spawn(move || answer(stream, &state));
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

/// Answers one client until it hangs up or the stand-in restarts.
fn answer(mut stream: UnixStream, state: &State) {
    let mut decoder = Decoder::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut kind = None;
    loop {
        while let Some(frame) = decoder.next_frame().unwrap() {
            let answer = match Message::decode(frame).unwrap() {
                Message::Hello(hello) => {
                    kind = Some(hello.client.kind);
                    Message::Welcome(welcome())
                }
                Message::Request(Request {
                    req,
                    body: RequestBody::Open(open),
                }) => {
                    let outcome = Outcome::Ok(opened(state, kind.unwrap(), open));
                    Message::Response(Response { req, outcome })
                }
                other => panic!("the terminal daemon wasn't to be sent {other:?}"),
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

/// Keeps `open`, which a client of `kind` asked, and runs its terminal unless one by its name
/// runs: the stand-in's answer.
fn opened(state: &State, kind: ClientKind, open: OpenRequest) -> ResponseBody {
    let terminal = Box::new(record(&open));
    let mut opens = state.opens.lock();
    let named = |(_, asked): &(ClientKind, OpenRequest)| asked.name == open.name;
    let existed = opens.asked.iter().any(named);
    opens.running.insert(terminal.name.clone());
    opens.asked.push((kind, open));
    state.changed.notify_all();
    ResponseBody::Opened { terminal, existed }
}

fn welcome() -> Welcome {
    Welcome {
        protocol: PROTOCOL,
        release: "1.0.0".into(),
        daemon_version: "1".into(),
        client_id: 1,
        actor: Actor::system(),
        features: Vec::new(),
    }
}

/// The terminal `open` asks for, as the stand-in says it runs.
fn record(open: &OpenRequest) -> TerminalRecord {
    let Place::Worktree {
        selector: Selector::Path(cwd),
        ..
    } = &open.place
    else {
        panic!("the terminal daemon wasn't to be asked for {:?}", open.place);
    };
    let Naming::Exactly(name) = &open.name else {
        panic!("the terminal daemon wasn't to be asked for {:?}", open.name);
    };
    TerminalRecord {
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
        held: false,
    }
}
