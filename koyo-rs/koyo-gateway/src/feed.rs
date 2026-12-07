//! The feed (`Request::Watch`): local callers that follow the gateway's state. Each is sent the
//! whole of it when it starts watching, and the whole again each time it changes.
//!
//! Whatever changes the state nudges the feed. Its thread reads the state again and sends it on
//! only when it differs from what it sent last, so a watcher gets one snapshot for each change
//! however many nudges the change made, and every snapshot comes from that one thread, in order.

use std::collections::HashMap;
use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use koyo_gateway_control::framing;
use koyo_gateway_control::{Failure, Snapshot};

use crate::gateway::Gateway;

/// How long a write to a watcher may wait. Its socket's buffer holds many snapshots, so a
/// watcher that leaves it full this long isn't reading, and is let go.
const WRITE_WAIT: Duration = Duration::from_secs(1);

enum Nudge {
    /// The state may have changed.
    Changed,
    /// A watcher to send the state to from now on, the whole of it first, as the reply to its
    /// `Watch`.
    Watch(u64, UnixStream),
    /// A watcher whose connection ended.
    Unwatch(u64),
}

pub struct Feed {
    nudges: Sender<Nudge>,
    inbox: Receiver<Nudge>,
    next: AtomicU64,
}

impl Default for Feed {
    fn default() -> Feed {
        let (nudges, inbox) = crossbeam_channel::unbounded();
        Feed {
            nudges,
            inbox,
            next: AtomicU64::new(0),
        }
    }
}

impl Feed {
    /// Says the state may have changed.
    pub fn changed(&self) {
        let _ = self.nudges.send(Nudge::Changed);
    }

    /// Sends the state to `stream` from now on; its number, to stop by.
    pub fn watch(&self, stream: UnixStream) -> io::Result<u64> {
        stream.set_write_timeout(Some(WRITE_WAIT))?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let _ = self.nudges.send(Nudge::Watch(id, stream));
        Ok(id)
    }

    /// Stops sending to watcher `id`.
    pub fn unwatch(&self, id: u64) {
        let _ = self.nudges.send(Nudge::Unwatch(id));
    }
}

/// Sends the state to the watchers as it changes, for as long as the daemon runs. A watcher
/// that can't be written to is let go, its connection shut, which ends it on its own thread.
pub fn run(gateway: &Gateway) {
    let mut watchers: HashMap<u64, UnixStream> = HashMap::new();
    let mut last: Option<Snapshot> = None;
    while let Ok(nudge) = gateway.feed.inbox.recv() {
        let mut fresh = Vec::new();
        for nudge in std::iter::once(nudge).chain(gateway.feed.inbox.try_iter()) {
            match nudge {
                Nudge::Changed => {}
                Nudge::Watch(id, stream) => fresh.push((id, stream)),
                Nudge::Unwatch(id) => {
                    watchers.remove(&id);
                    fresh.retain(|(watching, _)| *watching != id);
                }
            }
        }
        let snapshot = gateway.snapshot();
        if last.as_ref() != Some(&snapshot) {
            watchers.retain(|_, stream| sent(stream, &snapshot));
        }
        for (id, stream) in fresh {
            if sent(&stream, &Ok::<&Snapshot, Failure>(&snapshot)) {
                watchers.insert(id, stream);
            }
        }
        last = Some(snapshot);
    }
}

/// Whether `frame` went out to `stream`; a stream it didn't is shut.
fn sent(stream: &UnixStream, frame: &impl serde::Serialize) -> bool {
    let written = framing::write(stream, frame);
    if let Err(error) = &written {
        log::info!("letting a watcher go: {error}");
        let _ = stream.shutdown(Shutdown::Both);
    }
    written.is_ok()
}
