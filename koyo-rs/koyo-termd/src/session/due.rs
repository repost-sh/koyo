//! When a session next has something to do of its own accord, so its thread sleeps until then
//! and no longer wakes on a timer: an idle terminal wakes for nothing.
//! Each duty its tick does has a time it falls due, or none while there's nothing to do: an
//! agent's lease running out, a pause ending a line of typing, the grace a closing program gets,
//! the screen kept 30 s after it changed, the status the output's flow or a bell says once quiet
//! follows, the preview read again a moment after new output, a lagging client looked at until
//! it has drained, a wait's screen looked at or its time running out, and the terminal closed
//! once its program ended as long ago as whoever opened it chose. A woken session does them all,
//! as the tick did, each when it's due.
//!
//! Until 2026-12-04 the tick ran four times a second whatever there was: 100 idle terminals woke
//! the daemon 463 times a second.

use std::time::{Duration, Instant};

use koyo_term_control::{Controller, now_ms};

use super::Session;
use crate::holder::manager::CLOSE_GRACE;

/// How long after a lagging client is first looked at it's looked at again, and how long the
/// preview waits after new output: the tick's period, which the person saw them by.
pub(super) const SOON: Duration = Duration::from_millis(250);

impl Session {
    /// The soonest time the session has something of its own to do, after `now`, if any.
    pub(super) fn next_due(&self, now: Instant) -> Option<Instant> {
        [
            self.lease_due(now),
            self.typing.as_ref().map(super::activity::Typing::ends),
            self.closing_due(now),
            self.kept.due(),
            self.pty.as_ref().and(self.status.next_change(now)),
            self.preview_due,
            self.views
                .values()
                .any(|attached| attached.lagging)
                .then(|| now + SOON),
            self.waits.due(),
            self.outlives,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// When an agent's lease runs out, on the clock the lease is kept on.
    fn lease_due(&self, now: Instant) -> Option<Instant> {
        let Some(Controller::Agent { lease_until_ms, .. }) = &self.record.control.holder else {
            return None;
        };
        let left = lease_until_ms.saturating_sub(now_ms());
        Some(now + Duration::from_millis(left))
    }

    /// When a closing program that hasn't ended is killed: its grace's end, which the tick
    /// kills it at.
    pub(super) fn grace_ends(&self) -> Option<Instant> {
        Some(self.pty.as_ref().and(self.closing)? + CLOSE_GRACE)
    }

    /// When the tick is next due for a closing program: its grace's end, and again each
    /// [`SOON`] after while it hasn't ended, as the tick kills it again.
    fn closing_due(&self, now: Instant) -> Option<Instant> {
        self.grace_ends()
            .map(|over| if over > now { over } else { now + SOON })
    }
}
