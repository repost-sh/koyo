//! How a terminal's program starts: what starts it is built first ([`launch`]), where the request
//! is read, as it may wait on the login shell, whose environment the first program here starts
//! from, or on Incus, asked what a container's shell takes; then, with the daemon's leave
//! ([`Starting`]), its terminal is opened, its thread started and its session kept ([`start`]),
//! none of which waits. The daemon's stop takes the leave away and waits for the starts that
//! hold it, so no program it didn't end outlives it, and it never waits on what may not end. A
//! program started again is started by its session's thread, which the stop ends after the
//! commands sent before it, taking the program with it, and drops those sent after.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use crossbeam_channel::{bounded, never, unbounded};
use koyo_term_control::{
    Actor, ErrorCode, EventKind, Exit, Handle, ProtocolError, Status, TerminalRecord, Theme,
};
use koyo_term_engine::{Engine, PromptScanner};
use parking_lot::Mutex;

use super::handoff::Handoff;
use super::{
    Ended, Live, RING_BYTES, Ring, SCROLLBACK_BYTES, Session, SessionHandle, commands, engine_size,
    held, persist, pty, status,
};
use crate::holder::manager::{self, Linked};
use crate::journal::Journal;
use crate::server::{Daemon, Starting};

/// What starts a terminal's program, built before its terminal is opened ([`launch`]).
pub struct Launch(pty::Command);

/// What starts `record`'s program in `theme`, the theme of the client that opened it: built
/// before the daemon's leave to start it is taken, as it may wait on the login shell or on Incus.
pub fn launch(
    daemon: &Daemon,
    record: &TerminalRecord,
    theme: Option<Theme>,
) -> Result<Launch, ProtocolError> {
    let start = program(record, theme.map(|theme| theme.dark));
    pty::command(&start, &daemon.host)
        .map(Launch)
        .map_err(|error| unstarted(&error))
}

/// Starts `launch`, `record`'s program, in its terminal, and the thread that owns it, with the
/// daemon's leave, `starting`, which keeps its session; `theme` is the theme of the client that
/// opened it, which it has until a client leads it. What the session keeps of it is returned.
/// `typed`, when it's given, is typed into its login shell once it's at its prompt.
pub fn start(
    starting: Starting<'_>,
    launch: Launch,
    (record, typed): (TerminalRecord, Option<String>),
    theme: Option<Theme>,
) -> Result<TerminalRecord, ProtocolError> {
    let handle = record.handle.clone();
    run(starting, &handle, move |daemon, live| {
        Session::new(daemon, (record, typed), live, theme, launch)
    })
}

/// Starts the thread that owns the terminal `handle`, whose session `make` makes on it, with the
/// daemon's leave, `starting`, which keeps the session once it's made. What the session keeps of
/// the terminal is returned.
pub(super) fn run(
    starting: Starting<'_>,
    handle: &Handle,
    make: impl FnOnce(Arc<Daemon>, Arc<Live>) -> Result<Session, ProtocolError> + Send + 'static,
) -> Result<TerminalRecord, ProtocolError> {
    let daemon = starting.daemon();
    let (cmd_tx, cmd_rx) = unbounded();
    let (ready_tx, ready_rx) = bounded(1);
    let live = Arc::new(Live::default());
    let thread = {
        let daemon = Arc::clone(daemon);
        let live = Arc::clone(&live);
        std::thread::Builder::new()
            .name(format!("term-{handle}"))
            .spawn(move || {
                let mut session = match make(daemon, live) {
                    Ok(session) => {
                        let _ = ready_tx.send(Ok(()));
                        session
                    }
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                        return;
                    }
                };
                session.opened();
                let handle = session.record.handle.clone();
                let daemon = Arc::clone(&session.daemon);
                let ran =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session.run(&cmd_rx)));
                if ran.is_err() {
                    log::error!(
                        "{handle}: the terminal's thread panicked; its program is no longer served"
                    );
                    daemon.session_ended(&handle, Ended::Crashed);
                }
            })
    };
    let thread = thread.map_err(|error| {
        ProtocolError::new(
            ErrorCode::Internal,
            format!("couldn't start a thread: {error}"),
        )
    })?;
    match ready_rx.recv() {
        Ok(Ok(())) => starting.add(SessionHandle {
            tx: cmd_tx,
            live,
            thread: Mutex::new(Some(thread)),
        }),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("the thread for {handle} ended before it started"),
        )),
    }
}

/// What starts `record`'s program, in a theme that's dark or not, as `dark` says, once one was.
fn program(record: &TerminalRecord, dark: Option<bool>) -> pty::Start<'_> {
    pty::Start {
        handle: &record.handle,
        worktree: record.worktree.as_ref(),
        command: &record.command,
        chat: record.chat.as_ref(),
        cwd: &record.cwd,
        runs_in: &record.runs_in,
        env: &record.env,
        account: record.account,
        dark,
    }
}

fn unstarted(error: &io::Error) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Internal,
        format!("couldn't start the program: {error}"),
    )
}

impl Session {
    fn new(
        daemon: Arc<Daemon>,
        (record, typed): (TerminalRecord, Option<String>),
        live: Arc<Live>,
        theme: Option<Theme>,
        launch: Launch,
    ) -> Result<Session, ProtocolError> {
        let dir = daemon.dir.terminal(&record.handle);
        let engine = persist::engine(&dir, engine_size(record.size), SCROLLBACK_BYTES)?;
        let mut session = Session::blank(daemon, record, live, engine, Ring::new(RING_BYTES));
        session.typed = typed;
        if let Some(theme) = theme {
            session.set_theme(theme);
        }
        session.spawn_with(launch)?;
        Ok(session)
    }

    /// `record`'s session before any program of its runs: its screen `engine`, its output's
    /// `ring`.
    pub(super) fn blank(
        daemon: Arc<Daemon>,
        record: TerminalRecord,
        live: Arc<Live>,
        engine: Engine,
        ring: Ring,
    ) -> Session {
        let journal = Journal::new(daemon.dir.terminal(&record.handle));
        let commands = commands::Commands::new(&journal);
        Session {
            daemon,
            record: TerminalRecord {
                pid: None,
                pinned: None,
                ..record
            },
            live,
            engine,
            ring,
            scanner: PromptScanner::new(),
            status: status::Tracker::default(),
            journal,
            commands,
            typing: None,
            pty: None,
            views: HashMap::new(),
            pinned_by: None,
            handoff: None,
            woken: never(),
            flowing: false,
            exit_rx: never(),
            closing: None,
            preview_due: None,
            kept: persist::Kept::default(),
            lead: super::lead::Lead::Never,
            waits: super::waits::Waits::default(),
            typed: None,
            outlives: None,
            said_opened: false,
        }
    }

    /// Starts `launch` under a holder of its own (`held`), which opens its terminal and keeps it,
    /// in place of the program before.
    pub(super) fn spawn_with(&mut self, launch: Launch) -> Result<(), ProtocolError> {
        let folder = self.daemon.dir.terminal(&self.record.handle);
        std::fs::create_dir_all(&folder).map_err(|error| unstarted(&error))?;
        let socket = manager::socket(&folder, self.record.incarnation);
        let koyo = &self.daemon.host.koyo;
        let linked = held::start(koyo, launch.0, self.record.size, &self.record.handle, &socket)
            .map_err(|error| unstarted(&error))?;
        let pid = self.hold(linked)?;
        self.set_status(Status::Running, "started");
        let incarnation = self.record.incarnation;
        self.tell(&EventKind::Spawned { pid, incarnation }, true);
        self.log_spawn();
        Ok(())
    }

    /// Holds the program `linked` reaches through its holder: what it prints relayed to the
    /// session, its end heard. Its pid.
    pub(super) fn hold(&mut self, linked: Linked) -> Result<u32, ProtocolError> {
        let Linked { link, from } = linked;
        let pid = link.pid;
        let (handoff, woken) = Handoff::new();
        let (exit_tx, exit_rx) = bounded::<Exit>(1);
        let name = format!("term-{}-read", self.record.handle);
        if let Err(error) = held::relay(&handoff, from, exit_tx, name) {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                format!("couldn't start the terminal's threads: {error}"),
            ));
        }
        self.pty = Some(link);
        self.handoff = Some(handoff);
        self.woken = woken;
        self.flowing = false;
        self.exit_rx = exit_rx;
        self.record.pid = Some(pid);
        self.record.exit = None;
        self.outlives = None;
        self.status = status::Tracker::default();
        Ok(pid)
    }

    /// The activity line for the program starting: opened by whoever opened the terminal,
    /// started again by the daemon.
    fn log_spawn(&mut self) {
        let program = if self.record.command.is_empty() {
            "the login shell".to_owned()
        } else {
            self.record.command.join(" ")
        };
        if self.record.incarnation > 1 {
            let action = format!("started {program} again");
            self.log(&Actor::system(), "respawn".into(), action, Ok(()));
            return;
        }
        let place = (self.record.worktree.as_ref())
            .map(|worktree| format!(" in {}", worktree.display_name()))
            .unwrap_or_default();
        let command = "open".to_owned();
        let by = self.record.created_by.clone();
        self.log(&by, command, format!("opened {program}{place}"), Ok(()));
    }
}
