//! A host's daemon of the tests' own: a stand-in for `koyo.term.v1.TerminalService`, served on
//! gRPC's runtime in this process (`koyo_rpc`) through the streams the gateway would hand out, or
//! at a socket in a folder as a daemon serves. It welcomes a session as another release's daemon
//! that takes this side's calls; told it's older, as a daemon that takes them otherwise; told it's
//! behind, it lacks every call, the session's first among them, as a daemon of a release before
//! this side's does. It answers an attach with the terminal's output from where
//! the attach asks, says what each attach asked for and which terminal each stream that ends
//! was of, and can be taken away and brought back. Its terminal can end with it, as a restart
//! ends it, refusing attaches until it runs again, which every session is told. It opens a
//! terminal by a fresh handle, keeping it until it's closed, lists those it keeps and finds
//! each by its handle, a respawn answering it as it is; told to, it holds the opens that come
//! until it's told to let them through. It says each size a view asks for on its stream, and
//! takes what's typed there to nowhere. A call that only sets what it doesn't keep (a theme) is answered done; one that reads or holds what it
//! doesn't keep, or stops it, is refused as unsupported.

mod service;

use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crossbeam_channel::{Receiver, Sender};
use futures::channel::mpsc::UnboundedSender;
use koyo_proto::term::v1 as pb;
use koyo_rpc::Origin;
use koyo_rpc::serve::{Accepted, Incoming};
use koyo_term_api::{
    Account, Actor, Control, Event, EventKind, Handle, OpenRequest, Size, Status, TerminalRecord,
};
use parking_lot::Mutex;
use tonic::service::Routes;

/// The release the host says it is of.
pub const RELEASE: &str = "9.9.0";

/// The host. Its clones are the same host, served while any of them is kept.
#[derive(Clone)]
pub struct Host {
    state: Arc<State>,
    /// What hands the server each connection made.
    accepted: Accepted<Origin>,
    /// The connections handed, until the first connection starts the server on them.
    incoming: Arc<Mutex<Option<Incoming<Origin>>>>,
}

/// What the host keeps, which its service answers from.
struct State {
    up: AtomicBool,
    /// Whether it lacks every call.
    behind: AtomicBool,
    /// The daemon version it welcomes a session as.
    daemon_version: AtomicU32,
    /// The terminal's output so far.
    output: Mutex<Vec<u8>>,
    /// The host's end of every connection made through its connector, to take them away.
    streams: Mutex<Vec<UnixStream>>,
    /// Where each session's events go, to tell every session what the daemon tells them all.
    sessions: Mutex<Vec<UnboundedSender<Result<pb::WatchResponse, tonic::Status>>>>,
    /// The number the next session is known by.
    next_session: AtomicU32,
    /// The version of the last event said, which the next takes one past.
    version: AtomicU64,
    /// Whether the terminal's program ended with the daemon it ran under, so an attach is
    /// refused until it runs again.
    ended: AtomicBool,
    /// What each attach asked to start from.
    attaches: Sender<Option<u64>>,
    /// The terminal of each attach stream that ended, as it ends.
    let_go: (Sender<Handle>, Receiver<Handle>),
    /// Each size a view asked for on its stream, as it asks.
    sizes: (Sender<Size>, Receiver<Size>),
    /// Whether each attach asked to lead immediately.
    attach_leads: (Sender<bool>, Receiver<bool>),
    /// Each `Lead` message a view sent on its stream.
    leads: (Sender<Handle>, Receiver<Handle>),
    /// The terminals opened and not closed yet.
    terminals: Mutex<Vec<TerminalRecord>>,
    /// Every terminal opened, closed since or not.
    opened: Mutex<Vec<Handle>>,
    /// Whether an open that comes waits until it's let through.
    holding: tokio::sync::watch::Sender<bool>,
    /// Each open, as it comes, before it's answered.
    opening: (Sender<OpenRequest>, Receiver<OpenRequest>),
}

impl Host {
    /// A host, up, whose terminal has printed `output`; and what each attach asks for.
    pub fn new(output: &str) -> (Host, Receiver<Option<u64>>) {
        let (attaches, asked) = crossbeam_channel::unbounded();
        let state = State {
            up: AtomicBool::new(true),
            behind: AtomicBool::new(false),
            daemon_version: AtomicU32::new(koyo_term_api::DAEMON_VERSION),
            output: Mutex::new(output.as_bytes().to_vec()),
            streams: Mutex::default(),
            sessions: Mutex::default(),
            next_session: AtomicU32::new(1),
            version: AtomicU64::new(0),
            ended: AtomicBool::new(false),
            attaches,
            let_go: crossbeam_channel::unbounded(),
            sizes: crossbeam_channel::unbounded(),
            attach_leads: crossbeam_channel::unbounded(),
            leads: crossbeam_channel::unbounded(),
            terminals: Mutex::default(),
            opened: Mutex::default(),
            holding: tokio::sync::watch::Sender::new(false),
            opening: crossbeam_channel::unbounded(),
        };
        let (accepted, incoming) = koyo_rpc::serve::accepted();
        let host = Host {
            state: Arc::new(state),
            accepted,
            incoming: Arc::new(Mutex::new(Some(incoming))),
        };
        (host, asked)
    }

    /// What a client is handed to reach it: a stream to it while it's up.
    pub fn connector(&self) -> impl Fn() -> io::Result<UnixStream> + Send + Sync + 'static {
        let host = self.clone();
        move || host.connect()
    }

    fn connect(&self) -> io::Result<UnixStream> {
        if !self.state.up.load(Ordering::Acquire) {
            return Err(io::Error::from(io::ErrorKind::ConnectionRefused));
        }
        self.serve()?;
        let (ours, theirs) = UnixStream::pair()?;
        self.state.streams.lock().push(ours.try_clone()?);
        self.accepted.hand(ours, Origin::Here)?;
        Ok(theirs)
    }

    /// Starts the server on the connections handed to it, the first time it's asked.
    fn serve(&self) -> io::Result<()> {
        let runtime = koyo_rpc::runtime()?;
        let Some(incoming) = self.incoming.lock().take() else {
            return Ok(());
        };
        let state = Arc::clone(&self.state);
        let routes = move |_: &Origin| Routes::new(service::served(&state));
        runtime.spawn(koyo_rpc::serve::serve(incoming, routes, std::future::pending()));
        Ok(())
    }

    /// Serves at `socket` too, as a daemon in its folder does.
    pub fn listen(&self, socket: &Path) -> io::Result<()> {
        self.serve()?;
        let listener = koyo_daemon::bind(socket)?;
        let accepted = self.accepted.clone();
        std::thread::spawn(move || {
            let ended = accepted.hand_every(&listener, &Origin::Here);
            log::warn!("the tests' host stopped listening: {ended}");
        });
        Ok(())
    }

    /// Whether it can be reached from now on.
    pub fn set_up(&self, up: bool) {
        self.state.up.store(up, Ordering::Release);
    }

    /// Lacks every call from now on, the session's first among them, as a daemon of a release
    /// before this side's calls does: each is answered `UNIMPLEMENTED`.
    pub fn behind(&self) {
        self.state.behind.store(true, Ordering::Release);
    }

    /// Welcomes sessions from now on as a daemon of a build before the oldest whose calls this
    /// side's are taken rightly by (`OLDEST_DAEMON`), which has every call.
    pub fn older(&self) {
        let older = koyo_term_api::OLDEST_DAEMON - 1;
        self.state.daemon_version.store(older, Ordering::Release);
    }

    /// The terminal prints `more`, which attaches from now on are sent.
    pub fn print(&self, more: &str) {
        self.state.output.lock().extend_from_slice(more.as_bytes());
    }

    /// The terminal's program ends with the daemon, as a restart ends it: an attach is refused
    /// as the daemon refuses one, until it runs again.
    pub fn end(&self) {
        self.state.ended.store(true, Ordering::Release);
    }

    /// The terminal `handle` runs again, as the daemon runs one that ended with it, having
    /// printed `output`: attaches are answered from now on, and every session is told it
    /// opened.
    pub fn run_again(&self, handle: &Handle, output: &str) {
        *self.state.output.lock() = output.as_bytes().to_vec();
        self.state.ended.store(false, Ordering::Release);
        let version = self.state.version.fetch_add(1, Ordering::AcqRel) + 1;
        let terminal = TerminalRecord {
            version,
            ..record(handle.clone())
        };
        let said = pb::WatchResponse::from(&Event {
            handle: handle.clone(),
            version,
            kind: EventKind::Opened {
                terminal: Box::new(terminal),
            },
        });
        (self.state.sessions.lock())
            .retain(|session| session.unbounded_send(Ok(said.clone())).is_ok());
    }

    /// Holds the opens that come from now on, each unanswered, until `let_opens`.
    pub fn hold_opens(&self) {
        self.state.holding.send_replace(true);
    }

    /// Lets the opens held through, each answered, and answers those that come after at once.
    pub fn let_opens(&self) {
        self.state.holding.send_replace(false);
    }

    /// Each open as it comes, before it's answered.
    pub fn opens(&self) -> Receiver<OpenRequest> {
        self.state.opening.1.clone()
    }

    /// The terminal of each attach stream that ends, as it ends: let go by its client, or cut.
    pub fn let_go(&self) -> Receiver<Handle> {
        self.state.let_go.1.clone()
    }

    /// Each size a view asks for on its stream, as it asks.
    pub fn sizes(&self) -> Receiver<Size> {
        self.state.sizes.1.clone()
    }

    /// Whether each attach asked to lead immediately, in the order attaches arrived.
    pub fn attach_leads(&self) -> Receiver<bool> {
        self.state.attach_leads.1.clone()
    }

    /// Each `Lead` message a view sent on its stream, by terminal handle.
    pub fn leads(&self) -> Receiver<Handle> {
        self.state.leads.1.clone()
    }

    /// Every terminal it opened, closed since or not.
    pub fn opened(&self) -> Vec<Handle> {
        self.state.opened.lock().clone()
    }

    /// The terminals it keeps: opened and not closed.
    pub fn terminals(&self) -> Vec<Handle> {
        (self.state.terminals.lock().iter())
            .map(|record| record.handle.clone())
            .collect()
    }

    /// Ends every connection made through its connector, as a host that goes away does.
    pub fn cut(&self) {
        for stream in self.state.streams.lock().drain(..) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// The terminal `handle` as the host keeps it.
fn record(handle: Handle) -> TerminalRecord {
    TerminalRecord {
        handle,
        worktree: None,
        title: None,
        cwd: "/".into(),
        runs_in: "/".into(),
        command: Vec::new(),
        env: std::collections::BTreeMap::new(),
        account: Account::InUse,
        size: Size::cells(80, 24),
        created_ms: 0,
        created_by: Actor::system(),
        incarnation: 1,
        pid: Some(1),
        exit: None,
        status: Status::Prompt,
        status_reason: String::new(),
        last_exit: None,
        progress: None,
        control: Control::default(),
        attached_clients: 1,
        last_output_ms: 0,
        pinned: None,
        chat: None,
        runs: "zsh".into(),
        process: None,
        close_after_exit: koyo_term_api::CloseAfterExit::Never,
        version: 0,
    }
}
