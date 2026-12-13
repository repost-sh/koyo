//! The daemon itself: what every connection shares, and the request dispatch to the
//! registry and the sessions. Its life, the accept loop and the signals, are `listen`'s.
//! `docs/terminals.md` 5.1 and 5.4.

mod clients;
mod reads;
mod stopping;

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32};

use koyo_daemon::{Stopper, Stopping};
use koyo_term_control::{
    ErrorCode, EventKind, Exit, Handle, Input, Paste, ProtocolError, Request, ResponseBody,
    Selector, Status, TermDir, TerminalRecord, TerminalSummary, now_ms,
};
use parking_lot::{Condvar, Mutex, RwLock};

use crate::connection::{Client, done};
use crate::contained::Opened;
use crate::host::Host;
use crate::registry::Registry;
use crate::resolve::{self, Terminal};
use crate::route::{OnTerminal, Route, Whole, route};
use crate::session::{Cmd, Ended, Reply, SessionHandle};
pub(crate) use stopping::{LAST_ANSWERS, Starting};
use stopping::Sessions;

pub struct Daemon {
    pub dir: TermDir,
    /// The machine it runs on, which it builds terminals from.
    pub host: Host,
    pub registry: Mutex<Registry>,
    clients: Mutex<HashMap<u32, Arc<Client>>>,
    /// Told as a client leaves.
    left: Condvar,
    sessions: Mutex<Sessions>,
    /// The sessions held clients started, counted against their bound.
    pub(crate) held_opened: Opened,
    /// Told as the last session starting is added or fails.
    started: Condvar,
    next_client: AtomicU32,
    stopping: AtomicBool,
    /// Held shared by each request being answered, and by the daemon's stop at last alone.
    answering: RwLock<()>,
    /// Stops the accept loop.
    stopper: Stopper,
    /// Stops every connection's reading, each waiting on `reading` besides its socket.
    stops_reading: Stopper,
    reading: Stopping,
    started_ms: u64,
}

impl Daemon {
    /// A daemon of `host` over `dir` remembering `registry`, its accept loop stopped through
    /// `stopper`.
    pub fn new(dir: TermDir, registry: Registry, stopper: Stopper, host: Host) -> io::Result<Daemon> {
        let (stops_reading, reading) = koyo_daemon::stopper()?;
        Ok(Daemon {
            dir,
            host,
            registry: Mutex::new(registry),
            clients: Mutex::default(),
            left: Condvar::new(),
            sessions: Mutex::default(),
            held_opened: Opened::default(),
            started: Condvar::new(),
            next_client: AtomicU32::new(1),
            stopping: AtomicBool::new(false),
            answering: RwLock::new(()),
            stopper,
            stops_reading,
            reading,
            started_ms: now_ms(),
        })
    }

    /// Optional features this build has, matched against a client's capabilities.
    pub fn features(&self) -> Vec<String> {
        Vec::new()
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

    /// Answers a request, on the connection's thread, once its target is resolved against the
    /// client's reach; requests about a terminal's process go to its session, which answers in
    /// its own time.
    pub fn request(self: &Arc<Self>, client: &Arc<Client>, request: Request) {
        let req = request.req;
        let Some(_answering) = self.answering() else {
            client.respond(req, Err(stopping::refused()));
            return;
        };
        match route(request.body) {
            Route::Terminal(handle, on) => match resolve::terminal(self, client, handle) {
                Ok(terminal) => self.on_terminal(client, req, &terminal, on),
                Err(error) => client.respond(req, Err(error)),
            },
            Route::Open(open) => match crate::open::open(self, client, req, open) {
                Ok(Some(body)) => client.respond(req, Ok(body)),
                Ok(None) => {}
                Err(error) => client.respond(req, Err(error)),
            },
            Route::Terminals { worktree, status } => {
                let outcome = self.list(client, worktree.as_ref(), status.as_deref());
                client.respond(req, outcome);
            }
            Route::Worktrees => {
                let seen = |record: &TerminalRecord| resolve::sees(client, record);
                let worktrees = self.registry.lock().worktrees(seen);
                client.respond(req, Ok(ResponseBody::Worktrees { worktrees }));
            }
            Route::Daemon(whole) => match resolve::whole(client) {
                Ok(()) => self.whole(client, req, whole),
                Err(error) => client.respond(req, Err(error)),
            },
        }
    }

    fn on_terminal(&self, client: &Arc<Client>, req: u32, terminal: &Terminal, on: OnTerminal) {
        match on {
            OnTerminal::Session(cmd) => {
                let cmd = cmd(Reply::new(Arc::clone(client), req));
                self.to_session(client, req, terminal, cmd);
            }
            OnTerminal::Rename {
                name,
                title,
                labels,
            } => self.rename(client, req, terminal, (name, title, labels)),
            OnTerminal::Close => self.close(client, req, terminal),
            OnTerminal::ReadLog {
                kind,
                from,
                max_bytes,
            } => client.respond(req, self.read_log(terminal, kind, from, max_bytes)),
            OnTerminal::ReadScreenshot { path } => {
                client.respond(req, self.read_screenshot(terminal, &path));
            }
        }
    }

    fn whole(&self, client: &Client, req: u32, whole: Whole) {
        match whole {
            Whole::Theme(theme) => {
                self.set_theme(client, theme);
                client.respond(req, done());
            }
            Whole::Diagnostics { log_bytes } => client.respond(req, self.diagnostics(log_bytes)),
            Whole::Shutdown => {
                log::info!("client {} asked the daemon to shut down", client.id);
                self.stop();
                client.respond(req, done());
            }
        }
    }

    /// Renames a terminal, its session if it runs, else the registry's record of it; a name
    /// another terminal of the worktree has is refused.
    fn rename(
        &self,
        client: &Arc<Client>,
        req: u32,
        terminal: &Terminal,
        (name, title, labels): (Option<String>, Option<String>, Option<BTreeSet<String>>),
    ) {
        let handle = terminal.handle();
        if let Some(name) = &name
            && let Err(error) = self.check_name(client, handle, name)
        {
            return client.respond(req, Err(error));
        }
        if self.session(handle).is_none() {
            return client.respond(req, self.rename_remembered(handle, name, title, labels));
        }
        let reply = Reply::new(Arc::clone(client), req);
        let cmd = Cmd::Rename {
            reply,
            name,
            title,
            labels,
        };
        self.to_session(client, req, terminal, cmd);
    }

    /// Closes a running terminal through its session; forgets one that isn't running.
    fn close(&self, client: &Arc<Client>, req: u32, terminal: &Terminal) {
        if self.session(terminal.handle()).is_none() {
            return client.respond(req, self.forget(terminal.handle()));
        }
        let reply = Some(Reply::new(Arc::clone(client), req));
        self.to_session(client, req, terminal, Cmd::Close { reply });
    }

    /// Hands `cmd` to the session of `terminal`, which answers `req` itself; says why not when
    /// there's no session to hand it to.
    fn to_session(&self, client: &Arc<Client>, req: u32, terminal: &Terminal, cmd: Cmd) {
        let handle = terminal.handle();
        let error = match self.live_session(handle) {
            Ok(session) => {
                if session.tx.send(cmd).is_ok() {
                    return;
                }
                ProtocolError::new(ErrorCode::Internal, "the terminal's thread is gone")
            }
            Err(error) if matches!(cmd, Cmd::ReadScreen { .. }) => {
                let record = self.registry.lock().get(handle).cloned();
                let dir = self.dir.terminal(handle);
                match record.and_then(|record| crate::session::kept_screen(&dir, &record)) {
                    Some(screen) => {
                        return client.respond(req, Ok(ResponseBody::Screen(Box::new(screen))));
                    }
                    None => error,
                }
            }
            Err(error) => error,
        };
        client.respond(req, Err(error));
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
    ) -> Result<ResponseBody, ProtocolError> {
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
        Ok(ResponseBody::Terminals { terminals })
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
    ) -> Result<ResponseBody, ProtocolError> {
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
        Ok(ResponseBody::Done)
    }

    /// Drops a remembered terminal that has no session.
    fn forget(&self, handle: &Handle) -> Result<ResponseBody, ProtocolError> {
        let Some(record) = self.registry.lock().remove(handle) else {
            return Err(ProtocolError::new(
                ErrorCode::TerminalNotFound,
                format!("no terminal {handle}"),
            ));
        };
        self.gone(&record);
        Ok(ResponseBody::Done)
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
        }
    }

    /// Bytes for a terminal, on the connection's thread.
    pub fn input(&self, client: &Arc<Client>, input: Input) {
        let bytes = input.bytes;
        self.typed(client, input.index, |client_id| Cmd::Input {
            client_id,
            bytes,
        });
    }

    /// Text pasted into a terminal, on the connection's thread.
    pub fn paste(&self, client: &Arc<Client>, paste: Paste) {
        let text = paste.text;
        self.typed(client, paste.index, |client_id| Cmd::Paste {
            client_id,
            text,
        });
    }

    /// Hands what the client typed into the terminal at its `index` to the terminal's session,
    /// when the client still reaches it: a terminal run again as a chat's is no held client's.
    fn typed(&self, client: &Arc<Client>, index: u32, cmd: impl FnOnce(u32) -> Cmd) {
        let Some(handle) = client.handle_at(index) else {
            log::debug!(
                "client {} typed into index {index}, which it hasn't attached",
                client.id
            );
            return;
        };
        if let Err(error) = resolve::terminal(self, client, handle.clone()) {
            return client.event(&handle, EventKind::Refused { error });
        }
        match self.session(&handle) {
            Some(session) => {
                let _ = session.tx.send(cmd(client.id));
            }
            None => client.event(
                &handle,
                EventKind::Refused {
                    error: ProtocolError::new(ErrorCode::Exited, "the terminal has no program"),
                },
            ),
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
