//! How the daemon stops, asked to or on a signal: it takes no more requests, answering each it
//! refuses with why, and answers the ones it's answering; then it lets no session start, waits
//! for those starting, which wait on nothing (`session::spawning`), and ends every program; and
//! stops each connection's reading, whose thread answers what it read, then closes it once what
//! it owes the client is written. A request it read is answered, even one whose program asked
//! it to stop, within the stop's deadline ([`LAST_ANSWERS`]); what a connection's client sent
//! that it hadn't read is never read, and the client sees the connection end. No program it
//! started outlives it. The waits on requests and on connections have their deadline, past
//! which the daemon goes all the same; a session's thread waits on nothing but its program's
//! end, which it hastens (`Session::end_program`).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use koyo_term_control::{ErrorCode, Handle, ProtocolError, TerminalRecord};
use parking_lot::RwLockReadGuard;

use super::Daemon;
use crate::session::{Cmd, SessionHandle};

/// How long the stopping daemon waits for its last answers: first for the requests being
/// answered, then for its connections to answer what they read and write what they owe; and
/// how long a connection that ended waits for what it owes to be written.
pub(crate) const LAST_ANSWERS: Duration = Duration::from_millis(500);

/// The daemon's sessions, by their terminal's handle; how many are starting; and whether the
/// daemon's stop ended them, after which none starts.
#[derive(Default)]
pub(crate) struct Sessions {
    pub live: HashMap<Handle, Arc<SessionHandle>>,
    starting: usize,
    ended: bool,
}

/// Leave to start a session, held while its program's terminal is opened and its thread
/// started: [`Starting::add`] keeps the session once it has.
pub(crate) struct Starting<'a> {
    daemon: &'a Arc<Daemon>,
}

impl<'a> Starting<'a> {
    /// The daemon that gave the leave.
    pub fn daemon(&self) -> &'a Arc<Daemon> {
        self.daemon
    }

    /// Keeps `session`, which started, and its record, and sends it its terminal's commands
    /// from now on: what it keeps of its terminal is returned.
    pub fn add(self, session: SessionHandle) -> Result<TerminalRecord, ProtocolError> {
        let record = (session.live.record.lock().clone())
            .ok_or_else(|| ProtocolError::new(ErrorCode::Internal, "the session kept no record"))?;
        self.daemon.registry.lock().put(record.clone());
        let handle = record.handle.clone();
        (self.daemon.sessions.lock().live).insert(handle, Arc::new(session));
        Ok(record)
    }
}

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        let mut sessions = self.daemon.sessions.lock();
        sessions.starting -= 1;
        if sessions.starting == 0 {
            self.daemon.started.notify_all();
        }
    }
}

/// Why a stopping daemon refuses what it's asked: worth asking again of the daemon started next.
pub(crate) fn refused() -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, "the terminal daemon is stopping").retryable()
}

impl Daemon {
    /// Asks the daemon to stop; the accept loop wakes and ends.
    pub fn stop(&self) {
        if self.stopping.swap(true, Ordering::AcqRel) {
            return;
        }
        self.stopper.stop();
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::Acquire)
    }

    /// Leave to answer a request, held while it's answered; `None` once the daemon stops,
    /// when it takes no more. Only the stop takes the lock alone, so a request never waits on
    /// it: one that can't share the lock is one the daemon is stopping under.
    pub(super) fn answering(&self) -> Option<RwLockReadGuard<'_, ()>> {
        let answering = self.answering.try_read()?;
        (!self.is_stopping()).then_some(answering)
    }

    /// Leave to start a session, which opening its program's terminal holds; refused once the
    /// daemon's stop has ended its sessions.
    pub(crate) fn starting(self: &Arc<Self>) -> Result<Starting<'_>, ProtocolError> {
        let mut sessions = self.sessions.lock();
        if sessions.ended {
            return Err(refused());
        }
        sessions.starting += 1;
        Ok(Starting { daemon: self })
    }

    /// Winds the daemon down once its accept loop ended: no request is taken from now on, the
    /// ones being answered are, every program is ended, and each connection is closed once
    /// it answered what it read and what's queued for its client is written.
    pub fn finish(&self) {
        self.stopping.store(true, Ordering::Release);
        if self
            .answering
            .try_write_until(Instant::now() + LAST_ANSWERS)
            .is_none()
        {
            log::warn!("stopping with requests still being answered");
        }
        self.end_sessions();
        self.end_connections();
    }

    /// Stops every connection's reading, whose thread answers what it read, then closes it
    /// once what it owes its client is written, and waits for them to go: those left at the
    /// deadline are closed. A connection that says hello from now on goes at once, as its
    /// reading was stopped before it began.
    fn end_connections(&self) {
        let deadline = Instant::now() + LAST_ANSWERS;
        self.stops_reading.stop();
        let mut clients = self.clients.lock();
        let left = self.left.wait_while_until(&mut clients, |clients| !clients.is_empty(), deadline);
        if left.timed_out() {
            log::warn!("stopping with {} connections still answering", clients.len());
        }
        for client in clients.values() {
            client.outbound.close();
        }
    }

    /// Lets no session start, waits for those starting, then ends every program and waits for
    /// the sessions to go.
    fn end_sessions(&self) {
        let mut sessions = self.sessions.lock();
        sessions.ended = true;
        while sessions.starting > 0 {
            self.started.wait(&mut sessions);
        }
        let live: Vec<Arc<SessionHandle>> = sessions.live.values().cloned().collect();
        drop(sessions);
        for session in &live {
            let _ = session.tx.send(Cmd::Shutdown);
        }
        for session in live {
            if let Some(thread) = session.thread.lock().take() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use koyo_term_control::TermDir;

    use super::*;
    use crate::host::tests::host;
    use crate::registry::Registry;

    /// A daemon at `name` under the target folder, whose stop no one asks for.
    fn daemon(name: &str) -> Daemon {
        let dir = TermDir::at(Path::new(env!("KOYO_TARGET_DIR")).join("test-daemons").join(name));
        let registry = Registry::load(dir.registry());
        let (stopper, _stopping) = koyo_daemon::stopper().unwrap();
        Daemon::new(dir, registry, stopper, host("/bin/sh")).unwrap()
    }

    #[test]
    fn the_stop_waits_for_the_sessions_starting_and_lets_none_start_after() {
        let daemon = Arc::new(daemon("stopping-starts"));
        let starting = daemon.starting().unwrap();
        std::thread::scope(|scope| {
            let finishing = scope.spawn(|| daemon.finish());
            while daemon.starting().is_ok() {
                std::thread::park_timeout(Duration::from_millis(1));
            }
            assert!(!finishing.is_finished());
            drop(starting);
            finishing.join().unwrap();
        });
        let refused = daemon.starting().err().unwrap();
        assert_eq!(refused.message, "the terminal daemon is stopping");
    }
}
