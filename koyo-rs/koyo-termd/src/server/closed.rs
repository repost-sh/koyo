//! Closing a terminal, and what a closed one leaves. A close ends the terminal for everyone at
//! once: it leaves the registry and every list, its folder goes, and the clients hear it closed.
//! But what it leaves, its last screen, the newest of its output and how its program ended
//! (`session::Remains`), stays in memory a while for whoever names its handle, an agent still
//! waiting on it or about to read it, as of a terminal that ended. Nothing more is done with it.
//! A restart forgets it, as it forgets everything else the daemon holds only in memory.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_term_control::{
    CloseAfterExit, ErrorCode, EventKind, FoundTerminal, Handle, LogRead, ProtocolError,
    TerminalRecord, TerminalSummary, now_ms,
};

use super::Daemon;
use crate::resolve::no_terminal;
use crate::route::OnTerminal;
use crate::session::{Cmd, LEASE_MS, Remains, waited_at_once};

/// How long a closed terminal is still read: an agent's lease of control, since an agent still
/// at work with a terminal acts within its lease, and so has it closed under it within this.
pub(crate) const LINGER: Duration = Duration::from_millis(LEASE_MS);

/// The most closed terminals kept at once: one closed past it lets the oldest go.
const MOST: usize = 32;

/// How many terminals let go are still known to have been closed, for what's said of them: a
/// handle each, a few kilobytes in all.
const KNOWN_GONE: usize = 256;

/// The closed terminals still kept, the oldest first, and the handles of the last let go.
#[derive(Default)]
pub(crate) struct Closed {
    kept: VecDeque<(Arc<Remains>, Instant)>,
    gone: VecDeque<Handle>,
}

/// What became of a closed terminal.
enum Closing {
    /// It's kept.
    Kept(Arc<Remains>),
    /// It was let go, its window over or room made for others.
    Gone,
}

/// The terminal a handle names, as the daemon has it.
pub enum Found {
    /// Open, its program running or not: as a list shows it.
    Open(Box<TerminalSummary>),
    /// Closed a moment ago: what it left.
    Closed(Arc<Remains>),
    /// Closed, and what it left let go.
    Gone,
    /// None the daemon knows of.
    Unknown,
}

impl Closed {
    /// Keeps what a terminal closed at `now` leaves, letting the oldest go when there's no room.
    fn keep(&mut self, remains: Remains, now: Instant) {
        if self.kept.len() == MOST {
            self.let_oldest_go();
        }
        self.kept.push_back((Arc::new(remains), now));
    }

    /// Lets go of those whose window is over at `now`.
    fn expire(&mut self, now: Instant) {
        while (self.kept.front()).is_some_and(|(_, closed_at)| *closed_at + LINGER <= now) {
            self.let_oldest_go();
        }
    }

    /// The closed terminal `handle`, as of `now`: those whose window is over are let go first.
    fn find(&mut self, handle: &Handle, now: Instant) -> Option<Closing> {
        self.expire(now);
        let kept = self.kept.iter().find(|(remains, _)| remains.summary.record.handle == *handle);
        match kept {
            Some((remains, _)) => Some(Closing::Kept(Arc::clone(remains))),
            None => self.gone.contains(handle).then_some(Closing::Gone),
        }
    }

    fn let_oldest_go(&mut self) {
        let Some((remains, _)) = self.kept.pop_front() else {
            return;
        };
        if self.gone.len() == KNOWN_GONE {
            self.gone.pop_front();
        }
        self.gone.push_back(remains.summary.record.handle.clone());
    }
}

impl Daemon {
    /// The terminal `handle`, looked for where a close takes it from, in that order: its
    /// session, the registry, then what closed terminals left. A close takes it from the first
    /// two and keeps what it leaves under the registry's lock ([`Daemon::put_away`]), so a
    /// terminal being closed is found open or closed, never neither.
    pub fn find(&self, handle: &Handle) -> Found {
        if let Some(session) = self.session(handle)
            && let Some(record) = session.live.record.lock().clone()
        {
            let preview = session.live.preview.lock().clone();
            return Found::Open(Box::new(TerminalSummary { record, preview }));
        }
        let remembered = self.registry.lock().get(handle).cloned();
        if let Some(record) = remembered {
            let preview = String::new();
            return Found::Open(Box::new(TerminalSummary { record, preview }));
        }
        match self.closed.lock().find(handle, Instant::now()) {
            Some(Closing::Kept(remains)) => Found::Closed(remains),
            Some(Closing::Gone) => Found::Gone,
            None => Found::Unknown,
        }
    }

    /// Lets go of what the terminals closed long enough ago left, whether or not anyone asks.
    pub fn let_closed_go(&self) {
        self.closed.lock().expire(Instant::now());
    }

    /// Closes each terminal without a session, its program gone with a daemon before this one or
    /// with its thread, that ended as long ago as whoever opened it chose: one a daemon's restart
    /// ended didn't end of itself, and is left to whoever opened it to run again. How long until
    /// the next is due, when one is.
    pub fn close_outlived(&self) -> Option<Duration> {
        let now = now_ms();
        let due: Vec<(Handle, u64)> = {
            let registry = self.registry.lock();
            let sessions = self.sessions.lock();
            (registry.iter())
                .filter(|record| !sessions.live.contains_key(&record.handle))
                .filter_map(|record| {
                    let CloseAfterExit::After(after) = record.close_after_exit else {
                        return None;
                    };
                    let ended = record.exit.filter(|exit| !exit.daemon_restart)?.ended_ms?;
                    let after = u64::try_from(after.as_millis()).unwrap_or(u64::MAX);
                    Some((record.handle.clone(), ended.saturating_add(after)))
                })
                .collect()
        };
        let mut next: Option<u64> = None;
        for (handle, at) in due {
            if at > now {
                next = Some(next.map_or(at - now, |next| next.min(at - now)));
                continue;
            }
            match self.forget(&handle) {
                Ok(()) => log::info!("{handle} closed, its program ended a while ago"),
                Err(error) => log::warn!("{handle}: couldn't close it: {}", error.message),
            }
        }
        next.map(Duration::from_millis)
    }

    /// Closes a terminal that has no session, its program gone with a daemon before this one:
    /// it leaves its record and the screen it kept, as any closed terminal leaves what it has.
    pub(super) fn forget(&self, handle: &Handle) -> Result<(), ProtocolError> {
        let record = (self.registry.lock().get(handle).cloned()).ok_or_else(|| no_terminal(handle))?;
        let remains = Remains::remembered(record, &self.dir.terminal(handle));
        if self.put_away(handle, remains) {
            Ok(())
        } else {
            Err(no_terminal(handle))
        }
    }

    /// Takes the closed terminal `handle` from the sessions and the registry and keeps what it
    /// leaves, all under the registry's lock ([`Daemon::find`]); then it's gone for the rest.
    /// Whether the registry had it, which a close that came first took.
    pub(super) fn put_away(&self, handle: &Handle, remains: Remains) -> bool {
        let mut registry = self.registry.lock();
        self.sessions.lock().live.remove(handle);
        let Some(record) = registry.remove(handle) else {
            return false;
        };
        self.closed.lock().keep(remains, Instant::now());
        drop(registry);
        self.gone(record);
        true
    }

    /// The terminal `handle` was closed and left the registry: its folder goes with all it
    /// kept, its screen, its scrollback and its logs, which are read only of a terminal the
    /// registry has, so nothing it printed outlives it but what it left in memory a while;
    /// then the registry is written out and the clients told, its last event.
    fn gone(&self, record: TerminalRecord) {
        let handle = &record.handle;
        let folder = self.dir.terminal(handle);
        if let Err(error) = std::fs::remove_dir_all(&folder)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("{handle}: couldn't remove {}: {error}", folder.display());
        }
        self.persist();
        let record = TerminalRecord {
            version: self.next_version(),
            ..record
        };
        self.broadcast(&record, &EventKind::Closed);
    }
}

/// Answers what's asked of the terminal `handle`, closed a moment ago, from what it left: the
/// terminal as it ended, its last screen and its output, and a wait on it at once; its logs went
/// with its folder. All else is refused, as nothing more is done with it.
pub(super) fn answer(handle: &Handle, remains: &Remains, on: OnTerminal) {
    match on {
        OnTerminal::Get(reply) => reply.ok(FoundTerminal {
            summary: remains.summary.clone(),
            closed_ms: Some(remains.closed_ms),
        }),
        OnTerminal::Session(Cmd::ReadScreen { reply }) => {
            let message = || format!("{handle} was closed, and kept no screen");
            let screen = (remains.screen.clone())
                .ok_or_else(|| ProtocolError::new(ErrorCode::Exited, message()));
            reply.send(screen);
        }
        OnTerminal::Session(Cmd::ReadStream {
            reply,
            since,
            max_bytes,
        }) => reply.send(remains.tail.stream(since, max_bytes)),
        OnTerminal::Session(Cmd::Wait { reply, wait }) => {
            let lines = remains.screen.as_ref().map(|screen| screen.lines.as_slice());
            let record = &remains.summary.record;
            reply.send(waited_at_once(&wait, record, lines, Some(remains.closed_ms)));
        }
        OnTerminal::ReadLog { reply, .. } => reply.ok(LogRead {
            end: true,
            ..LogRead::default()
        }),
        OnTerminal::Session(cmd) => cmd.refuse(was_closed(handle)),
        OnTerminal::Respawn { reply, .. } => reply.err(was_closed(handle)),
        OnTerminal::Close(reply) => reply.err(was_closed(handle)),
    }
}

/// The refusal of what would change the closed terminal `handle`.
fn was_closed(handle: &Handle) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Exited,
        format!(
            "{handle} was closed: its last screen, output and exit are read for {} minutes after, \
             and nothing more is done with it",
            LINGER.as_secs() / 60
        ),
    )
}

/// That the terminal `handle` was closed, and what it left is no longer kept.
pub(crate) fn no_longer_kept(handle: &Handle) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::TerminalNotFound,
        format!("{handle} was closed, and what it showed and printed is no longer kept"),
    )
}

#[cfg(test)]
mod tests;
