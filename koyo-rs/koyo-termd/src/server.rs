//! The daemon itself: what every session shares, and the request dispatch to the registry and
//! the terminals' sessions. Its life, the accept loops and the signals, are `listen`'s.

mod clients;
mod reads;
mod stopping;

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};

use koyo_daemon::Stopper;
use bytes::Bytes;
use koyo_term_control::{
    ErrorCode, EventKind, Exit, Handle, ProtocolError, Selector, Size, Status, TermDir,
    TerminalRecord, TerminalSummary, now_ms,
};
use parking_lot::{Condvar, Mutex, RwLock};

use crate::connection::Client;
use crate::host::Host;
use crate::outbound::Lane;
use crate::registry::Registry;
use crate::request::{Reply, RequestBody};
use crate::resolve::{self, Terminal};
use crate::route::{OnTerminal, Route, Whole, route};
use crate::session::{Cmd, Ended, SessionHandle};
pub(crate) use stopping::Starting;
use stopping::Sessions;

pub struct Daemon {
    pub dir: TermDir,
    /// The machine it runs on, which it builds terminals from.
    pub host: Host,
    pub registry: Mutex<Registry>,
    clients: Mutex<HashMap<u32, Arc<Client>>>,
    sessions: Mutex<Sessions>,
    /// Told as the last session starting is added or fails.
    started: Condvar,
    next_client: AtomicU32,
    next_lane: AtomicU64,
    stopping: AtomicBool,
    /// Held shared by each request being answered, and by the daemon's stop at last alone.
    answering: RwLock<()>,
    /// Stops the accept loop.
    stopper: Stopper,
    started_ms: u64,
}

impl Daemon {
    /// A daemon of `host` over `dir` remembering `registry`, its accept loop stopped through
    /// `stopper`.
    pub fn new(dir: TermDir, registry: Registry, stopper: Stopper, host: Host) -> Daemon {
        Daemon {
            dir,
            host,
            registry: Mutex::new(registry),
            clients: Mutex::default(),
            sessions: Mutex::default(),
            started: Condvar::new(),
            next_client: AtomicU32::new(1),
            next_lane: AtomicU64::new(1),
            stopping: AtomicBool::new(false),
            answering: RwLock::new(()),
            stopper,
            started_ms: now_ms(),
        }
    }

    pub fn session(&self, handle: &Handle) -> Option<Arc<SessionHandle>> {
        self.sessions.lock().live.get(handle).cloned()
    }

    /// Keeps `client`'s theme, for the terminals it opens from now on, and has the running
    /// ones it leads take it.
    fn set_theme(&self, client: &Client, theme: koyo_term_control::Theme) {
        client.set_theme(theme);
        for session in self.sessions.lock().live.values() {
            let _ = session.tx.send(Cmd::FollowTheme);
        }
    }

    /// Carries out a request of `client`'s once its target is resolved against the client's
    /// reach, on a thread where it may block: requests about a terminal's process go to its
    /// session, which answers in its own time. What it refuses at once is returned, its reply
    /// let go unanswered.
    pub fn request(
        self: &Arc<Self>,
        client: &Arc<Client>,
        body: RequestBody,
    ) -> Result<(), ProtocolError> {
        let _answering = self.answering().ok_or_else(stopping::refused)?;
        match route(body) {
            Route::Terminal(handle, on) => {
                let terminal = resolve::terminal(self, client, handle)?;
                self.on_terminal(client, &terminal, on)
            }
            Route::Open { open, reply } => crate::open::open(self, open, reply),
            Route::Terminals {
                worktree,
                status,
                reply,
            } => {
                reply.ok(self.list(client, worktree.as_ref(), status.as_deref())?);
                Ok(())
            }
            Route::Worktrees(reply) => {
                let seen = |record: &TerminalRecord| resolve::sees(client, record);
                reply.ok(self.registry.lock().worktrees(seen));
                Ok(())
            }
            Route::Daemon(whole) => {
                resolve::whole(client)?;
                self.whole(client, whole);
                Ok(())
            }
        }
    }

    fn on_terminal(
        &self,
        client: &Client,
        terminal: &Terminal,
        on: OnTerminal,
    ) -> Result<(), ProtocolError> {
        match on {
            OnTerminal::Session(cmd) => self.to_session(terminal, cmd),
            OnTerminal::Rename {
                name,
                title,
                labels,
                reply,
            } => self.rename(client, terminal, (name, title, labels), reply),
            OnTerminal::Close(reply) => self.close(terminal, reply),
            OnTerminal::ReadLog {
                kind,
                from,
                max_bytes,
                reply,
            } => {
                reply.ok(self.read_log(terminal, kind, from, max_bytes)?);
                Ok(())
            }
            OnTerminal::ReadScreenshot { path, reply } => {
                reply.ok(self.read_screenshot(terminal, &path)?);
                Ok(())
            }
        }
    }

    fn whole(&self, client: &Client, whole: Whole) {
        match whole {
            Whole::Theme(theme, reply) => {
                self.set_theme(client, theme);
                reply.ok(());
            }
            Whole::Diagnostics { log_bytes, reply } => reply.send(self.diagnostics(log_bytes)),
            Whole::Shutdown(reply) => {
                log::info!("client {} asked the daemon to shut down", client.id);
                self.stop();
                reply.ok(());
            }
        }
    }

    /// Renames a terminal, its session if it runs, else the registry's record of it; a name
    /// another terminal of the worktree has is refused.
    fn rename(
        &self,
        client: &Client,
        terminal: &Terminal,
        (name, title, labels): (Option<String>, Option<String>, Option<BTreeSet<String>>),
        reply: Reply<()>,
    ) -> Result<(), ProtocolError> {
        let handle = terminal.handle();
        if let Some(name) = &name {
            self.check_name(client, handle, name)?;
        }
        if self.session(handle).is_none() {
            self.rename_remembered(handle, name, title, labels)?;
            reply.ok(());
            return Ok(());
        }
        let cmd = Cmd::Rename {
            reply,
            name,
            title,
            labels,
        };
        self.to_session(terminal, cmd)
    }

    /// Closes a running terminal through its session; forgets one that isn't running.
    fn close(&self, terminal: &Terminal, reply: Reply<()>) -> Result<(), ProtocolError> {
        if self.session(terminal.handle()).is_none() {
            self.forget(terminal.handle())?;
            reply.ok(());
            return Ok(());
        }
        self.to_session(terminal, Cmd::Close { reply })
    }

    /// Hands `cmd` to the session of `terminal`, which answers it itself; says why not when
    /// there's no session to hand it to, but for a screen read, which the screen the terminal
    /// kept answers.
    fn to_session(&self, terminal: &Terminal, cmd: Cmd) -> Result<(), ProtocolError> {
        let handle = terminal.handle();
        let error = match self.live_session(handle) {
            Ok(session) => {
                return session.tx.send(cmd).map_err(|_gone| {
                    ProtocolError::new(ErrorCode::Internal, "the terminal's thread is gone")
                });
            }
            Err(error) => error,
        };
        let Cmd::ReadScreen { reply } = cmd else {
            return Err(error);
        };
        let record = self.registry.lock().get(handle).cloned();
        let dir = self.dir.terminal(handle);
        let screen = record.and_then(|record| crate::session::kept_screen(&dir, &record));
        reply.ok(screen.ok_or(error)?);
        Ok(())
    }

    /// A session to send to; a remembered terminal without one is `exited`.
    fn live_session(&self, handle: &Handle) -> Result<Arc<SessionHandle>, ProtocolError> {
        if let Some(session) = self.session(handle) {
            return Ok(session);
        }
        if self.registry.lock().get(handle).is_some() {
            return Err(ProtocolError::new(
                ErrorCode::Exited,
                "the terminal's program ended with the daemon it ran under; open it again with respawn",
            ));
        }
        Err(ProtocolError::new(
            ErrorCode::TerminalNotFound,
            format!("no terminal {handle}"),
        ))
    }

    /// The terminal's record as the session keeps it, else as the registry remembers it.
    pub fn record(&self, handle: &Handle) -> Option<TerminalRecord> {
        if let Some(session) = self.session(handle)
            && let Some(record) = session.live.record.lock().clone()
        {
            return Some(record);
        }
        self.registry.lock().get(handle).cloned()
    }

    fn list(
        &self,
        client: &Client,
        worktree: Option<&Selector>,
        status: Option<&[Status]>,
    ) -> Result<Vec<TerminalSummary>, ProtocolError> {
        let path = resolve::listed(self, client, worktree)?;
        let registry = self.registry.lock();
        let sessions = self.sessions.lock();
        let terminals = registry
            .list(path.as_deref(), None)
            .into_iter()
            .map(|record| match sessions.live.get(&record.handle) {
                Some(session) => TerminalSummary {
                    record: session.live.record.lock().clone().unwrap_or(record),
                    preview: session.live.preview.lock().clone(),
                },
                None => TerminalSummary {
                    record,
                    preview: String::new(),
                },
            })
            .filter(|summary| status.is_none_or(|wanted| wanted.contains(&summary.record.status)))
            .filter(|summary| resolve::sees(client, &summary.record))
            .collect();
        Ok(terminals)
    }

    /// Whether `name` is free in the terminal's worktree, or already this terminal's: one that
    /// another terminal has is refused as an open by that name is, `client` told of that
    /// terminal only where it sees it (`resolve::named`).
    fn check_name(&self, client: &Client, handle: &Handle, name: &str) -> Result<(), ProtocolError> {
        crate::open::valid_name(name)?;
        let record = self.record(handle).ok_or_else(|| {
            ProtocolError::new(ErrorCode::TerminalNotFound, format!("no terminal {handle}"))
        })?;
        let registry = self.registry.lock();
        let worktree = record
            .worktree
            .as_ref()
            .map(|worktree| worktree.path.as_path());
        match registry.by_name(worktree, name) {
            Some(other) if other.handle != *handle => {
                resolve::named(client, other)?;
                Err(ProtocolError::new(
                    ErrorCode::NameTaken,
                    format!("{name} is {}", other.handle),
                )
                .with_details(koyo_term_control::ErrorDetails::Existing {
                    handle: other.handle.clone(),
                }))
            }
            _ => Ok(()),
        }
    }

    fn rename_remembered(
        &self,
        handle: &Handle,
        name: Option<String>,
        title: Option<String>,
        labels: Option<BTreeSet<String>>,
    ) -> Result<(), ProtocolError> {
        let mut registry = self.registry.lock();
        let mut record = registry.get(handle).cloned().ok_or_else(|| {
            ProtocolError::new(ErrorCode::TerminalNotFound, format!("no terminal {handle}"))
        })?;
        if let Some(name) = name {
            record.give_name(name);
        }
        if let Some(title) = title {
            record.title = Some(title);
        }
        if let Some(labels) = labels {
            record.labels = labels;
        }
        let event = EventKind::Renamed {
            name: record.name.clone(),
            title: record.title.clone(),
            labels: record.labels.clone(),
        };
        registry.put(record.clone());
        drop(registry);
        self.persist();
        self.broadcast(&record, &event);
        Ok(())
    }

    /// Drops a remembered terminal that has no session.
    fn forget(&self, handle: &Handle) -> Result<(), ProtocolError> {
        let Some(record) = self.registry.lock().remove(handle) else {
            return Err(ProtocolError::new(
                ErrorCode::TerminalNotFound,
                format!("no terminal {handle}"),
            ));
        };
        self.gone(&record);
        Ok(())
    }

    /// The terminal `handle` was closed and left the registry: its folder goes with all it
    /// kept, its screen, its scrollback and its logs, which are read only of a terminal the
    /// registry has, so nothing it printed outlives it; then the registry is written out and the
    /// clients told.
    fn gone(&self, record: &TerminalRecord) {
        let handle = &record.handle;
        let folder = self.dir.terminal(handle);
        if let Err(error) = std::fs::remove_dir_all(&folder)
            && error.kind() != io::ErrorKind::NotFound
        {
            log::warn!("{handle}: couldn't remove {}: {error}", folder.display());
        }
        self.persist();
        self.broadcast(record, &EventKind::Closed);
    }

    pub fn persist(&self) {
        if let Err(error) = self.registry.lock().persist() {
            log::error!("couldn't write the registry: {error}");
        }
    }

    /// Called by a session's thread as it ends. A program the daemon's stop ended is kept as
    /// ended by it, and the daemon writes its registry out last, so the daemon started next
    /// tells it from one whose daemon died under it, which records nothing (`Registry::load`).
    pub fn session_ended(&self, handle: &Handle, ended: &Ended) {
        self.sessions.lock().live.remove(handle);
        match ended {
            Ended::Closed => {
                let record = self.registry.lock().remove(handle);
                if let Some(record) = record {
                    self.gone(&record);
                }
                log::info!("{handle} closed");
            }
            Ended::Crashed => {
                let exit = Exit {
                    code: None,
                    signal: None,
                    daemon_restart: false,
                };
                let mut registry = self.registry.lock();
                let record = (registry.get(handle).cloned()).map(|record| {
                    ended_by_daemon(record, exit, "the daemon lost the terminal's thread")
                });
                if let Some(record) = &record {
                    registry.put(record.clone());
                }
                drop(registry);
                self.persist();
                if let Some(record) = &record {
                    self.broadcast(record, &EventKind::Exited { exit });
                }
            }
            Ended::Shutdown => {
                let exit = Exit {
                    code: None,
                    signal: None,
                    daemon_restart: true,
                };
                let mut registry = self.registry.lock();
                let running =
                    (registry.get(handle).cloned()).filter(|record| record.exit.is_none());
                if let Some(record) = running {
                    registry.put(ended_by_daemon(record, exit, "the daemon was stopped"));
                }
            }
            Ended::Left => {
                log::info!("{handle}: left to its holder");
            }
        }
    }

    /// Bytes `client` typed into `handle`, shown on `lane`.
    pub fn input(&self, client: &Client, (handle, lane): (&Handle, &Lane), bytes: Bytes) {
        let typed = Cmd::Input {
            lane: lane.id,
            bytes,
        };
        self.typed(client, handle, lane, typed);
    }

    /// Text `client` pasted into `handle`, shown on `lane`.
    pub fn paste(&self, client: &Client, (handle, lane): (&Handle, &Lane), text: String) {
        let pasted = Cmd::Paste {
            lane: lane.id,
            text,
        };
        self.typed(client, handle, lane, pasted);
    }

    /// The size of the view of `client`'s that shows `handle` on `lane`.
    pub fn resize(&self, client: &Client, (handle, lane): (&Handle, &Lane), size: Size) {
        let sized = Cmd::Resize {
            lane: lane.id,
            size,
        };
        self.typed(client, handle, lane, sized);
    }

    /// Makes the view of `client`'s on `lane` lead `handle`'s size and theme.
    pub fn lead(&self, client: &Client, (handle, lane): (&Handle, &Lane)) {
        self.typed(client, handle, lane, Cmd::Lead { lane: lane.id });
    }

    /// Hands what the client typed or sized on `lane` to the terminal's session, when the
    /// client still reaches it, a terminal run again as a chat's being no held client's; else
    /// tells the client why not on `lane`.
    fn typed(&self, client: &Client, handle: &Handle, lane: &Lane, cmd: Cmd) {
        if let Err(error) = resolve::terminal(self, client, handle.clone()) {
            return lane.refused(&error);
        }
        match self.session(handle) {
            Some(session) => {
                let _ = session.tx.send(cmd);
            }
            None => lane.refused(&ProtocolError::new(
                ErrorCode::Exited,
                "the terminal has no program",
            )),
        }
    }

    /// `client` let `handle` go from the view it showed it in on `lane`.
    pub fn detached(&self, client: &Client, handle: &Handle, lane: &Lane) {
        if client.detach(lane.id)
            && let Some(session) = self.session(handle)
        {
            let _ = session.tx.send(Cmd::Detached { lane: lane.id });
        }
    }
}

/// `record`, whose program the daemon ended as `exit` says, for `reason`.
fn ended_by_daemon(mut record: TerminalRecord, exit: Exit, reason: &str) -> TerminalRecord {
    record.pid = None;
    record.exit = Some(exit);
    record.status = Status::Exited;
    reason.clone_into(&mut record.status_reason);
    record
}
