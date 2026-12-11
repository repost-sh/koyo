//! The host's terminal daemon, followed while containers are kept (`docs/cloud.md` 3.5): each
//! time the service reaches it, the first time and once it's back after it went, as after its
//! restart, which ended every terminal's program, each keeper is asked to run its container's
//! processes again ([`Ask::RunProcesses`]). While it can't be reached, it's tried again from a
//! second, twice as long each time, to a minute.

use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, select};
use koyo_daemon::backoff::Backoff;

use super::Ask;
use crate::service::Service;

/// The waits between tries to reach the terminal daemon while it can't be.
const AGAIN: Backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(60));

impl Service {
    /// Follows the host's terminal daemon on a thread of its own, unless one does, until the
    /// service stops.
    pub(super) fn follow_terminals(self: &Arc<Self>) {
        let mut following = self.cloud.keepers.following.lock();
        if following.is_some() {
            return;
        }
        let (stop, stopping) = crossbeam_channel::bounded::<()>(1);
        let service = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("workspace-terminals".into())
            .spawn(move || service.follow(&stopping));
        match started {
            Ok(_) => *following = Some(stop),
            Err(error) => log::error!("couldn't follow the terminals: {error}"),
        }
    }

    /// Follows the terminal daemon until `stopping` says to stop: each time it's reached, every
    /// keeper asked to run its processes, then the daemon heard until it goes.
    fn follow(&self, stopping: &Receiver<()>) {
        let mut again = AGAIN;
        loop {
            let wait = match self.terminals.follow() {
                Ok(Some(followed)) => {
                    again.reset();
                    for kept in self.cloud.keepers.kept.lock().values() {
                        let _ = kept.asks.send(Ask::RunProcesses);
                    }
                    loop {
                        select! {
                            recv(stopping) -> _ => return,
                            recv(followed.heard()) -> heard => if heard.is_err() {
                                break;
                            },
                        }
                    }
                    log::info!("the terminals went");
                    Duration::ZERO
                }
                Ok(None) => again.next_wait(),
                Err(failure) => {
                    log::warn!("{}", failure.message);
                    again.next_wait()
                }
            };
            match stopping.recv_timeout(wait) {
                Err(RecvTimeoutError::Timeout) => {}
                Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}
