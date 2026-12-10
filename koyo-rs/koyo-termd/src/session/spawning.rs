//! How a terminal's program starts: what starts it is built first ([`launch`]), which may wait
//! on the login shell, whose environment the first program here starts from, or on Incus, asked
//! what a container's shell takes; then, with the daemon's leave ([`Starting`]), its terminal is
//! opened, its thread started and its session kept ([`start`]), none of which waits. The
//! daemon's stop takes the leave away and waits for the starts that hold it, so no program it
//! didn't end outlives it, and it never waits on what may not end.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use crossbeam_channel::{bounded, never, unbounded};
use koyo_term_control::{
    Actor, ErrorCode, EventKind, Exit, ProtocolError, Status, TerminalRecord, Theme,
};
use koyo_term_engine::PromptScanner;
use parking_lot::Mutex;
use portable_pty::CommandBuilder;

use super::handoff::Handoff;
use super::{
    Ended, Live, RING_BYTES, Ring, SCROLLBACK_BYTES, Session, SessionHandle, activity, commands,
    engine_size, persist, pty, signal_number, status,
};
use crate::journal::Journal;
use crate::server::{Daemon, Starting};

/// What starts a terminal's program, built before its terminal is opened ([`launch`]).
pub struct Launch(CommandBuilder);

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
pub fn start(
    starting: Starting<'_>,
    launch: Launch,
    record: TerminalRecord,
    theme: Option<Theme>,
) -> Result<TerminalRecord, ProtocolError> {
    let daemon = starting.daemon();
    let (cmd_tx, cmd_rx) = unbounded();
    let (ready_tx, ready_rx) = bounded(1);
    let live = Arc::new(Live::default());
    let handle = record.handle.clone();
    let thread = {
        let daemon = Arc::clone(daemon);
        let live = Arc::clone(&live);
        std::thread::Builder::new()
            .name(format!("term-{}", record.name))
            .spawn(move || {
                let session = match Session::new(daemon, record, live, theme, launch) {
                    Ok(session) => {
                        let _ = ready_tx.send(Ok(()));
                        session
                    }
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                        return;
                    }
                };
                let handle = session.record.handle.clone();
                let daemon = Arc::clone(&session.daemon);
                let ran =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session.run(&cmd_rx)));
                if ran.is_err() {
                    log::error!(
                        "{handle}: the terminal's thread panicked; its program is no longer served"
                    );
                    daemon.session_ended(&handle, &Ended::Crashed);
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
        env: &record.env,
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
        record: TerminalRecord,
        live: Arc<Live>,
        theme: Option<Theme>,
        launch: Launch,
    ) -> Result<Session, ProtocolError> {
        let dir = daemon.dir.terminal(&record.handle);
        let engine = persist::engine(&dir, engine_size(record.size), SCROLLBACK_BYTES)?;
        let journal = Journal::new(dir);
        let commands = commands::Commands::new(&journal);
        let mut session = Session {
            daemon,
            record: TerminalRecord {
                pid: None,
                pinned: None,
                ..record
            },
            live,
            engine,
            ring: Ring::new(RING_BYTES),
            scanner: PromptScanner::new(),
            status: status::Tracker::default(),
            taken: HashMap::new(),
            journal,
            commands,
            typing: None,
            pty: None,
            clients: HashMap::new(),
            pinned_by: None,
            handoff: None,
            woken: never(),
            flowing: false,
            exit_rx: never(),
            closing: None,
            preview_due: None,
            kept: persist::Kept::default(),
            theme: None,
            stamps: 0,
        };
        if let Some(theme) = theme {
            session.set_theme(theme);
        }
        session.spawn_with(launch)?;
        Ok(session)
    }

    /// Starts the program again, on the session's own thread, which the daemon's stop ends
    /// after it: what starts it is built, then started.
    pub(super) fn spawn(&mut self) -> Result<(), ProtocolError> {
        let launch = launch(&self.daemon, &self.record, self.theme)?;
        self.spawn_with(launch)
    }

    /// Opens `launch`'s terminal and starts it there, replacing the PTY and the reader and
    /// waiter threads.
    fn spawn_with(&mut self, launch: Launch) -> Result<(), ProtocolError> {
        let spawned = pty::open(launch.0, self.record.size).map_err(|error| unstarted(&error))?;
        let pid = spawned.pty.pid;
        let name = self.record.name.clone();
        let (handoff, woken) = Handoff::new();
        let spawned_reader = handoff.read(spawned.reader, format!("term-{name}-read"));
        let (exit_tx, exit_rx) = bounded::<Exit>(1);
        let mut child = spawned.child;
        let spawned_waiter = std::thread::Builder::new()
            .name(format!("term-{name}-wait"))
            .spawn(move || {
                let exit = match child.wait() {
                    Ok(status) => Exit {
                        code: status
                            .signal()
                            .map_or(Some(status.exit_code() as i32), |_| None),
                        signal: status.signal().map(signal_number),
                        daemon_restart: false,
                    },
                    Err(error) => {
                        log::warn!("couldn't wait for the program: {error}");
                        Exit {
                            code: None,
                            signal: None,
                            daemon_restart: false,
                        }
                    }
                };
                let _ = exit_tx.send(exit);
            });
        if let Err(error) = spawned_reader.and(spawned_waiter) {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                format!("couldn't start the terminal's threads: {error}"),
            ));
        }
        self.pty = Some(spawned.pty);
        self.handoff = Some(handoff);
        self.woken = woken;
        self.flowing = false;
        self.exit_rx = exit_rx;
        self.record.pid = Some(pid);
        self.record.exit = None;
        self.status = status::Tracker::default();
        self.set_status(Status::Running, "started");
        self.publish(true);
        self.daemon.broadcast(
            &self.record.handle,
            &EventKind::Spawned {
                pid,
                incarnation: self.record.incarnation,
            },
        );
        self.log_spawn();
        Ok(())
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
        let command = format!("open {}", activity::quoted(&self.record.name, 80));
        let by = self.record.created_by.clone();
        self.log(&by, command, format!("opened {program}{place}"), Ok(()));
    }
}
