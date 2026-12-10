//! How the daemon stops, asked to or on a signal: it takes no more requests, answering each it
//! refuses with why, and answers the ones it's answering; then it lets no session start, waits
//! for those starting, and ends every program; and closes each connection once what it owes the
//! client is written. A request it took is answered, even one whose program asked it to stop,
//! and no program it started outlives it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use koyo_term_control::{ErrorCode, Handle, ProtocolError};
use parking_lot::RwLockReadGuard;

use super::Daemon;
use crate::session::{Cmd, SessionHandle};

/// How long the stopping daemon waits for its last answers: first for the requests being
/// answered, then for what it owes its clients to be written.
const LAST_ANSWERS: Duration = Duration::from_millis(500);

/// The daemon's sessions, by their terminal's handle; how many are starting; and whether the
/// daemon's stop ended them, after which none starts.
#[derive(Default)]
pub(crate) struct Sessions {
    pub live: HashMap<Handle, Arc<SessionHandle>>,
    starting: usize,
    ended: bool,
}

/// Leave to start a session, held while it starts: [`Starting::add`] adds it once it has.
pub(crate) struct Starting<'a> {
    daemon: &'a Daemon,
}

impl Starting<'_> {
    /// Starts sending `session`, which started, `handle`'s commands.
    pub fn add(self, handle: Handle, session: SessionHandle) {
        (self.daemon.sessions.lock().live).insert(handle, Arc::new(session));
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

    /// Leave to start a session, which its program's start holds; refused once the daemon's
    /// stop has ended its sessions.
    pub(crate) fn starting(&self) -> Result<Starting<'_>, ProtocolError> {
        let mut sessions = self.sessions.lock();
        if sessions.ended {
            return Err(refused());
        }
        sessions.starting += 1;
        Ok(Starting { daemon: self })
    }

    /// Winds the daemon down once its accept loop ended: no request is taken from now on, the
    /// ones being answered are, every program is ended, and each connection is closed once
    /// what's queued for its client is written.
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
        let deadline = Instant::now() + LAST_ANSWERS;
        for client in self.clients() {
            client.outbound.close_after(deadline);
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
        Daemon::new(dir, registry, stopper, host("/bin/sh"))
    }

    #[test]
    fn the_stop_waits_for_the_sessions_starting_and_lets_none_start_after() {
        let daemon = daemon("stopping-starts");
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
