//! How the daemon stops, asked to or on a signal: it takes no more requests and answers the
//! ones it's answering, ends its programs, and closes each connection once what it owes the
//! client is written. A request it took is answered, even one whose program asked it to stop.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use parking_lot::RwLockReadGuard;

use super::Daemon;
use crate::session::{Cmd, SessionHandle};

/// How long the stopping daemon waits for its last answers: first for the requests being
/// answered, then for what it owes its clients to be written.
const LAST_ANSWERS: Duration = Duration::from_millis(500);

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
    /// when it takes no more.
    pub(super) fn answering(&self) -> Option<RwLockReadGuard<'_, ()>> {
        let answering = self.answering.read();
        (!self.is_stopping()).then_some(answering)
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

    /// Ends every program and waits for the sessions to go.
    fn end_sessions(&self) {
        let sessions: Vec<Arc<SessionHandle>> = self.sessions.lock().values().cloned().collect();
        for session in &sessions {
            let _ = session.tx.send(Cmd::Shutdown);
        }
        for session in sessions {
            if let Some(thread) = session.thread.lock().take() {
                let _ = thread.join();
            }
        }
    }
}
