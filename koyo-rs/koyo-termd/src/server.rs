//! The daemon itself: what every session shares, and the request dispatch to the registry and
//! the terminals' sessions. Its life, the accept loops and the signals, are `listen`'s.

mod clients;
mod closed;
mod reads;
mod stopping;
mod without;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};

use koyo_daemon::Stopper;
use bytes::Bytes;
use koyo_term_control::{
    ErrorCode, EventKind, Exit, FoundTerminal, Handle, ProtocolError, Selector, Size, Status,
    TermDir, TerminalRecord, TerminalSummary,
};
use parking_lot::{Condvar, Mutex, RwLock};

use crate::connection::Client;
use crate::host::Host;
use crate::outbound::Lane;
use crate::registry::Registry;
use crate::request::{Reply, RequestBody};
use crate::resolve::{self, Reached, Terminal};
use crate::route::{OnTerminal, Route, Whole, route};
use crate::session::{Cmd, Ended, SessionHandle};
use closed::Closed;
pub use closed::Found;
pub(crate) use closed::no_longer_kept;
pub(crate) use stopping::Starting;
use stopping::Sessions;

pub struct Daemon {
    pub dir: TermDir,
    /// The machine it runs on, which it builds terminals from.
    pub host: Host,
    pub registry: Mutex<Registry>,
    clients: Mutex<HashMap<u32, Arc<Client>>>,
    sessions: Mutex<Sessions>,
    /// What terminals closed a moment ago left, read a while yet.
    closed: Mutex<Closed>,
    /// Told as the last session starting is added or fails.
    started: Condvar,
    next_client: AtomicU32,
    next_lane: AtomicU64,
    /// The version of the last event said, which the next takes one past (`Daemon::next_version`).
    version: AtomicU64,
    stopping: AtomicBool,
    /// Held shared by each request being answered, and by the daemon's stop at last alone.
    answering: RwLock<()>,
    /// Stops the accept loop.
    stopper: Stopper,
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
            closed: Mutex::default(),
            started: Condvar::new(),
            next_client: AtomicU32::new(1),
            next_lane: AtomicU64::new(1),
            version: AtomicU64::new(0),
            stopping: AtomicBool::new(false),
            answering: RwLock::new(()),
            stopper,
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
            Route::Terminals { worktree, reply } => {
                reply.ok(self.list(client, worktree.as_ref())?);
                Ok(())
            }
            Route::Daemon(whole) => {
                resolve::whole(client)?;
                self.whole(client, whole);
                Ok(())
            }
        }
    }

    /// Carries out what's asked of `terminal`; one closed a moment ago answers from what it left
    /// (`closed`).
    fn on_terminal(
        self: &Arc<Self>,
        client: &Arc<Client>,
        terminal: &Terminal,
        on: OnTerminal,
    ) -> Result<(), ProtocolError> {
        let summary = match terminal.reached() {
            Reached::Open(summary) => summary,
            Reached::Closed(remains) => {
                closed::answer(terminal.handle(), remains, on);
                return Ok(());
            }
        };
        match on {
            OnTerminal::Get(reply) => {
                reply.ok(FoundTerminal {
                    summary: (**summary).clone(),
                    closed_ms: None,
                });
                Ok(())
            }
            OnTerminal::Session(cmd) => {
                self.to_session(terminal, cmd);
                Ok(())
            }
            OnTerminal::Respawn {
                program,
                close_after_exit,
                reply,
            } => {
                let record = summary.record.clone();
                crate::open::respawn(self, (client, record), (program, close_after_exit), reply)
            }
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
        }
    }

    fn whole(&self, client: &Client, whole: Whole) {
        match whole {
            Whole::Theme(theme, reply) => {
                self.set_theme(client, theme);
                reply.ok(());
            }
            Whole::Shutdown(reply) => {
                log::info!("client {} asked the daemon to shut down", client.id);
                self.stop();
                reply.ok(());
            }
        }
    }

    /// Closes a running terminal through its session, and one that isn't running at once.
    fn close(&self, terminal: &Terminal, reply: Reply<()>) -> Result<(), ProtocolError> {
        if self.session(terminal.handle()).is_none() {
            self.forget(terminal.handle())?;
            reply.ok(());
            return Ok(());
        }
        self.to_session(terminal, Cmd::Close { reply });
        Ok(())
    }

    /// Hands `cmd` to the session of `terminal`, which answers it itself; one that has none,
    /// its session ended a moment ago or with a daemon before, is answered as it is then
    /// ([`Daemon::without_session`]).
    fn to_session(&self, terminal: &Terminal, cmd: Cmd) {
        let handle = terminal.handle();
        if let Some(cmd) = self.send_to(handle, cmd) {
            self.without_session(handle, cmd);
        }
    }

    /// Sends `cmd` to the session of `handle`, under the lock its session is let go under
    /// (`Daemon::put_away`), so what's sent before it's let go is in its queue as it goes, which
    /// it answers then (`Session::run`): `cmd` back, unsent, when it has none.
    pub(crate) fn send_to(&self, handle: &Handle, cmd: Cmd) -> Option<Cmd> {
        let sessions = self.sessions.lock();
        match sessions.live.get(handle) {
            Some(session) => session.tx.send(cmd).err().map(|unsent| unsent.0),
            None => Some(cmd),
        }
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
    ) -> Result<Vec<TerminalSummary>, ProtocolError> {
        let path = resolve::listed(self, client, worktree)?;
        let registry = self.registry.lock();
        let sessions = self.sessions.lock();
        let terminals = registry
            .list(path.as_deref())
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
            .filter(|summary| resolve::sees(client, &summary.record))
            .collect();
        Ok(terminals)
    }

    pub fn persist(&self) {
        if let Err(error) = self.registry.lock().persist() {
            log::error!("couldn't write the registry: {error}");
        }
    }

    /// Called by a session's thread as it ends. A program the daemon's stop ended is kept as
    /// ended by it, and the daemon writes its registry out last, so the daemon started next
    /// tells it from one whose daemon died under it, which records nothing (`Registry::load`).
    /// What a closed terminal leaves is kept to read a while ([`Daemon::put_away`]).
    pub fn session_ended(&self, handle: &Handle, ended: Ended) {
        match ended {
            Ended::Closed(remains) => {
                self.put_away(handle, *remains);
                log::info!("{handle} closed");
            }
            Ended::Crashed => {
                self.sessions.lock().live.remove(handle);
                let exit = Exit::now(None, None, false);
                let mut registry = self.registry.lock();
                let record = (registry.get(handle).cloned()).map(|record| TerminalRecord {
                    version: self.next_version(),
                    ..ended_by_daemon(record, exit, "the daemon lost the terminal's thread")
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
                self.sessions.lock().live.remove(handle);
                let exit = Exit::now(None, None, true);
                let mut registry = self.registry.lock();
                let running =
                    (registry.get(handle).cloned()).filter(|record| record.exit.is_none());
                if let Some(record) = running {
                    registry.put(ended_by_daemon(record, exit, "the daemon was stopped"));
                }
            }
            Ended::Left => {
                self.sessions.lock().live.remove(handle);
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
