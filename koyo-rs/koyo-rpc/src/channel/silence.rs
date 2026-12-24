//! Whether anything still comes over a connection asked for a sign of life each beat, as HTTP/2's
//! ping asks for one, 17 bytes that a peer answers with 17 of its own. A network that drops a
//! connection tells neither end, so its silence is all there is to go by: after [`BEATS`] in a row
//! with nothing heard, it's gone.
//!
//! Anything heard is a sign of life, not only a ping's answer, which waits its turn behind what the
//! peer is sending: a large file over a slow network would otherwise look like a network gone. So is
//! what's written going on once it had to wait, as only the peer taking what came before lets it.
//! The beats are counted as they pass here, so those that passed while the process was suspended, as
//! iOS suspends an app out of sight, count as one: the peer was asked nothing meanwhile.

use std::io;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at};

/// How many beats in a row nothing is heard for until the connection is taken for gone.
pub const BEATS: u32 = 5;

/// The beats since something was heard.
pub(super) struct Silence {
    beats: Interval,
    passed: u32,
    /// Whether what's written waits for the peer to take what came before.
    held_up: bool,
}

impl Silence {
    /// Counts from now, a beat each `beat`.
    pub(super) fn new(beat: Duration) -> Silence {
        let mut beats = interval_at(Instant::now() + beat, beat);
        beats.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Silence {
            beats,
            passed: 0,
            held_up: false,
        }
    }

    /// Something was heard.
    pub(super) fn broken(&mut self) {
        self.passed = 0;
        self.beats.reset();
    }

    /// Takes in what a write or a flush came to.
    pub(super) fn wrote<T>(&mut self, polled: &Poll<io::Result<T>>) {
        match polled {
            Poll::Pending => self.held_up = true,
            Poll::Ready(Ok(_)) if std::mem::take(&mut self.held_up) => self.broken(),
            Poll::Ready(_) => {}
        }
    }

    /// Whether it lasted [`BEATS`]; whoever polls it is woken at the next.
    pub(super) fn lasted(&mut self, cx: &mut Context<'_>) -> bool {
        while self.passed < BEATS && self.beats.poll_tick(cx).is_ready() {
            self.passed += 1;
        }
        self.passed >= BEATS
    }
}
