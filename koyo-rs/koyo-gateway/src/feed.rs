//! The feed (`GatewayService.FollowGateway`): local clients that follow the gateway's state. Each
//! is sent the whole of it when it starts following, and the whole again each time it changes.
//!
//! Whatever changes the state nudges the feed. Its thread reads the state again and holds it as
//! the latest only when it differs from the one before, so a follower gets one snapshot for each
//! change however many nudges the change made, and every snapshot comes from that one thread, in
//! order. A follower that reads slower than the state changes is sent the latest when it reads
//! next, never a queue of those it missed, and never the same state twice in a row.

use crossbeam_channel::{Receiver, Sender};
use koyo_pool_api::local::Snapshot;
use tokio::sync::watch;

use crate::gateway::Gateway;

pub struct Feed {
    nudges: Sender<()>,
    inbox: Receiver<()>,
    /// The latest state, once the thread read it first.
    latest: watch::Sender<Option<Snapshot>>,
}

impl Default for Feed {
    fn default() -> Feed {
        let (nudges, inbox) = crossbeam_channel::unbounded();
        Feed {
            nudges,
            inbox,
            latest: watch::Sender::new(None),
        }
    }
}

impl Feed {
    /// Says the state may have changed.
    pub fn changed(&self) {
        let _ = self.nudges.send(());
    }

    /// The state from now on: the latest, then each change.
    pub fn follow(&self) -> watch::Receiver<Option<Snapshot>> {
        self.latest.subscribe()
    }
}

/// Reads the state again on every nudge, for as long as the daemon runs, and holds it as the
/// latest when it changed.
pub fn run(gateway: &Gateway) {
    while gateway.feed.inbox.recv().is_ok() {
        for () in gateway.feed.inbox.try_iter() {}
        let snapshot = gateway.snapshot();
        gateway.feed.latest.send_if_modified(|latest| {
            let changed = latest.as_ref() != Some(&snapshot);
            if changed {
                *latest = Some(snapshot);
            }
            changed
        });
    }
}
