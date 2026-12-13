//! A host's daemon of the tests' own, reached over stream pairs as the gateway hands them
//! out: it welcomes a hello in this protocol as another build's daemon, refuses one when it's
//! told to speak another, answers an attach with the terminal's output from where the attach
//! asks, says what each attach asked for, and can be taken away and brought back. Its terminal
//! can end with it, as a restart ends it, refusing attaches until it runs again, which every
//! connection is told. It opens a terminal by a fresh handle, keeping it until it's closed, and
//! lists those it keeps; told to, it holds the opens that come until it's told to let them
//! through.

use std::io::{self, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_channel::{Receiver, Sender};
use koyo_term_wire::{
    Account, Actor, Control, Decoder, ErrorCode, Event, EventKind, Handle, Message, NameFrom,
    Naming, OpenRequest, Outcome, Output, PROTOCOL, ProtocolError, Request, RequestBody, Response,
    ResponseBody, Size, Speaks, Status, TerminalRecord, TerminalSummary, Welcome,
};
use parking_lot::{Condvar, Mutex};

/// The release the host says it is of.
pub const RELEASE: &str = "9.9.0";

#[derive(Clone)]
pub struct Host {
    shared: Arc<Shared>,
}

struct Shared {
    up: AtomicBool,
    /// The protocol it speaks.
    protocol: Mutex<u32>,
    /// The terminal's output so far.
    output: Mutex<Vec<u8>>,
    /// The server's end of every connection made, to take them away.
    streams: Mutex<Vec<UnixStream>>,
    /// What writes to each connection served, to tell it what the daemon tells every client.
    writers: Mutex<Vec<Arc<Mutex<UnixStream>>>>,
    /// Whether the terminal's program ended with the daemon it ran under, so an attach is
    /// refused until it runs again.
    ended: AtomicBool,
    /// What each attach asked to start from.
    attaches: Sender<Option<u64>>,
    /// The terminals opened and not closed yet.
    terminals: Mutex<Vec<TerminalRecord>>,
    /// Every terminal opened, closed since or not.
    opened: Mutex<Vec<Handle>>,
    /// Whether an open that comes waits, with the connection it came on, until it's let through.
    holding: Mutex<bool>,
    let_through: Condvar,
    /// Each open, as it comes, before it's answered.
    opening: (Sender<OpenRequest>, Receiver<OpenRequest>),
}

impl Host {
    /// A host, up, whose terminal has printed `output`; and what each attach asks for.
    pub fn new(output: &str) -> (Host, Receiver<Option<u64>>) {
        let (attaches, asked) = crossbeam_channel::unbounded();
        let shared = Shared {
            up: AtomicBool::new(true),
            protocol: Mutex::new(PROTOCOL),
            output: Mutex::new(output.as_bytes().to_vec()),
            streams: Mutex::default(),
            writers: Mutex::default(),
            ended: AtomicBool::new(false),
            attaches,
            terminals: Mutex::default(),
            opened: Mutex::default(),
            holding: Mutex::new(false),
            let_through: Condvar::new(),
            opening: crossbeam_channel::unbounded(),
        };
        let host = Host {
            shared: Arc::new(shared),
        };
        (host, asked)
    }

    /// What a client is handed to reach it: a stream to it while it's up.
    pub fn connector(&self) -> impl Fn() -> io::Result<UnixStream> + Send + Sync + 'static {
        let host = self.clone();
        move || host.connect()
    }

    fn connect(&self) -> io::Result<UnixStream> {
        if !self.shared.up.load(Ordering::Acquire) {
            return Err(io::Error::from(io::ErrorKind::ConnectionRefused));
        }
        let (ours, theirs) = UnixStream::pair()?;
        self.shared.streams.lock().push(ours.try_clone()?);
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || serve(&shared, ours));
        Ok(theirs)
    }

    /// Serves at `socket` too, as a daemon in its folder does.
    pub fn listen(&self, socket: &std::path::Path) -> io::Result<()> {
        let listener = koyo_daemon::bind(socket)?;
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || serve(&shared, stream));
            }
        });
        Ok(())
    }

    /// Whether it can be reached from now on.
    pub fn set_up(&self, up: bool) {
        self.shared.up.store(up, Ordering::Release);
    }

    /// Speaks `protocol` from the next hello on.
    pub fn speak(&self, protocol: u32) {
        *self.shared.protocol.lock() = protocol;
    }

    /// The terminal prints `more`, which attaches from now on are sent.
    pub fn print(&self, more: &str) {
        self.shared.output.lock().extend_from_slice(more.as_bytes());
    }

    /// The terminal's program ends with the daemon, as a restart ends it: an attach is refused
    /// as the daemon refuses one, until it runs again.
    pub fn end(&self) {
        self.shared.ended.store(true, Ordering::Release);
    }

    /// The terminal `handle` runs again, as the daemon runs one that ended with it, having
    /// printed `output`: attaches are answered from now on, and every connection is told it
    /// opened.
    pub fn run_again(&self, handle: &Handle, output: &str) {
        *self.shared.output.lock() = output.as_bytes().to_vec();
        self.shared.ended.store(false, Ordering::Release);
        let opened = Message::Event(Event {
            handle: handle.clone(),
            kind: EventKind::Opened {
                terminal: Box::new(record(handle.clone())),
            },
        });
        (self.shared.writers.lock()).retain(|writer| send(writer, &opened).is_ok());
    }

    /// Holds the opens that come from now on, each unanswered, until `let_opens`.
    pub fn hold_opens(&self) {
        *self.shared.holding.lock() = true;
    }

    /// Lets the opens held through, each answered, and answers those that come after at once.
    pub fn let_opens(&self) {
        *self.shared.holding.lock() = false;
        self.shared.let_through.notify_all();
    }

    /// Each open as it comes, before it's answered.
    pub fn opens(&self) -> Receiver<OpenRequest> {
        self.shared.opening.1.clone()
    }

    /// Every terminal it opened, closed since or not.
    pub fn opened(&self) -> Vec<Handle> {
        self.shared.opened.lock().clone()
    }

    /// The terminals it keeps: opened and not closed.
    pub fn terminals(&self) -> Vec<Handle> {
        (self.shared.terminals.lock().iter())
            .map(|record| record.handle.clone())
            .collect()
    }

    /// Ends every connection to it, as a host that goes away does.
    pub fn cut(&self) {
        for stream in self.shared.streams.lock().drain(..) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// Serves a connection: each request answered in turn, but an open, which may be held, answered
/// on a thread of its own, so what's asked meanwhile is answered meanwhile.
fn serve(shared: &Arc<Shared>, mut stream: UnixStream) {
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    let writer = Arc::new(Mutex::new(writer));
    shared.writers.lock().push(Arc::clone(&writer));
    let mut decoder = Decoder::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        decoder.feed(&buf[..n]);
        while let Ok(Some(frame)) = decoder.next_frame() {
            let answers = match Message::decode(frame) {
                Ok(Message::Hello(_)) => vec![hello(shared)],
                Ok(Message::Request(Request {
                    req,
                    body: RequestBody::Open(request),
                })) => {
                    let (shared, writer) = (Arc::clone(shared), Arc::clone(&writer));
                    std::thread::spawn(move || {
                        let opened = done(req, opened(&shared, request));
                        let _ = send(&writer, &opened);
                    });
                    Vec::new()
                }
                Ok(Message::Request(request)) => answer(shared, request),
                _ => Vec::new(),
            };
            for answer in answers {
                if send(&writer, &answer).is_err() {
                    return;
                }
            }
        }
    }
}

/// Writes `message` whole to the connection `writer` writes to.
fn send(writer: &Mutex<UnixStream>, message: &Message) -> io::Result<()> {
    let mut out = Vec::new();
    message.encode(&mut out).map_err(io::Error::other)?;
    writer.lock().write_all(&out)
}

/// A welcome as a daemon of another build, or the refusal of one that speaks another
/// protocol.
fn hello(shared: &Shared) -> Message {
    let protocol = *shared.protocol.lock();
    if protocol == PROTOCOL {
        return Message::Welcome(Welcome {
            protocol,
            release: RELEASE.into(),
            daemon_version: "0".into(),
            client_id: 1,
            actor: Actor::system(),
            features: Vec::new(),
        });
    }
    let speaks = Speaks {
        protocol,
        release: RELEASE.into(),
    };
    Message::Response(Response {
        req: 0,
        outcome: Outcome::Err(ProtocolError::speaks_other(speaks, PROTOCOL)),
    })
}

fn answer(shared: &Shared, Request { req, body }: Request) -> Vec<Message> {
    let (handle, since_offset) = match body {
        RequestBody::Attach {
            handle,
            since_offset,
            ..
        } => (handle, since_offset),
        RequestBody::Close { handle, .. } => {
            shared.terminals.lock().retain(|record| record.handle != handle);
            return vec![done(req, ResponseBody::Done)];
        }
        RequestBody::ListTerminals { .. } => {
            let terminals = (shared.terminals.lock().iter())
                .map(|record| TerminalSummary {
                    record: record.clone(),
                    preview: String::new(),
                })
                .collect();
            return vec![done(req, ResponseBody::Terminals { terminals })];
        }
        _ => return vec![done(req, ResponseBody::Done)],
    };
    let _ = shared.attaches.send(since_offset);
    if shared.ended.load(Ordering::Acquire) {
        let ended = ProtocolError::new(
            ErrorCode::Exited,
            "the terminal's program ended with the daemon it ran under; open it again with respawn",
        );
        return vec![Message::Response(Response {
            req,
            outcome: Outcome::Err(ended),
        })];
    }
    let offset = since_offset.unwrap_or(0);
    let output = shared.output.lock().clone();
    let from = usize::try_from(offset).map_or(output.len(), |at| at.min(output.len()));
    let attached = ResponseBody::Attached {
        terminal: Box::new(record(handle)),
        index: 0,
        offset,
    };
    vec![
        done(req, attached),
        Message::Output(Output {
            index: 0,
            offset,
            bytes: output[from..].to_vec().into(),
        }),
    ]
}

/// Opens the terminal `request` asks for by a fresh handle, once opens aren't held, called as
/// it asks, after the shell when it names none, its name given or made as the host's would be.
fn opened(shared: &Shared, request: OpenRequest) -> ResponseBody {
    let name = match &request.name {
        Naming::Exactly(name) | Naming::After(name) => name.clone(),
        Naming::Shell => "zsh".to_owned(),
    };
    let (name_from, account) = (request.name.name_from(), request.account);
    let _ = shared.opening.0.send(request);
    let mut holding = shared.holding.lock();
    while *holding {
        shared.let_through.wait(&mut holding);
    }
    drop(holding);
    let terminal = TerminalRecord {
        name,
        name_from,
        account,
        ..record(Handle::generate())
    };
    shared.terminals.lock().push(terminal.clone());
    shared.opened.lock().push(terminal.handle.clone());
    ResponseBody::Opened {
        terminal: Box::new(terminal),
        existed: false,
    }
}

fn done(req: u32, body: ResponseBody) -> Message {
    Message::Response(Response {
        req,
        outcome: Outcome::Ok(body),
    })
}

fn record(handle: Handle) -> TerminalRecord {
    TerminalRecord {
        held: false,
        handle,
        worktree: None,
        name: "zsh".into(),
        title: None,
        cwd: "/".into(),
        runs_in: "/".into(),
        command: Vec::new(),
        env: std::collections::BTreeMap::new(),
        account: Account::InUse,
        size: Size::cells(80, 24),
        labels: std::collections::BTreeSet::new(),
        created_ms: 0,
        created_by: Actor::system(),
        incarnation: 1,
        pid: Some(1),
        exit: None,
        status: Status::Idle,
        status_reason: "prompt".into(),
        last_exit: None,
        progress: None,
        control: Control::default(),
        attached_clients: 1,
        last_output_ms: 0,
        pinned: None,
        chat: None,
        name_from: NameFrom::Given,
    }
}
