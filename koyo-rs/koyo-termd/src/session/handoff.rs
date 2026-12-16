//! The program's output from the thread that relays it from the holder (`held::relay`) to the
//! session thread. One more call by the relay between reads (waking the session thread, each
//! time) slows a flood by about a quarter (measured, when the daemon read the PTY itself), so
//! the relay only reads: it appends to a buffer the session thread takes, and wakes that thread
//! only once it said it sleeps. While output flows the session thread doesn't sleep: it looks
//! again `LOOK_AGAIN` later, so the relay never has to wake it. How the holder reads the PTY
//! itself is `pty::read_spinning`'s.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender, bounded, never};
use parking_lot::Mutex;

use super::{FRAME_BYTES, Session};

/// How long the session thread waits before it looks for more output, while output flows.
pub const LOOK_AGAIN: Duration = Duration::from_micros(500);
/// The most output kept for the session thread; past it the reader stops reading, and the
/// program waits, until the session thread took some.
const MOST: usize = 4 << 20;
/// The reader's first buffer: a few reads of a flood.
const FIRST: usize = 16 * 1024;
/// How often a reader held back looks whether there's room again.
const ROOM_AGAIN: Duration = Duration::from_millis(1);

pub struct Handoff {
    state: Mutex<State>,
    /// The session thread sleeps until woken: the next output wakes it.
    armed: AtomicBool,
    wake: Sender<()>,
    /// How much the last take took, to size the reader's next buffer.
    last: AtomicUsize,
}

struct State {
    bytes: Vec<u8>,
    /// The reader stopped: the program's side of the PTY is closed.
    closed: bool,
}

/// What the session thread took.
pub struct Taken {
    pub bytes: Vec<u8>,
    pub closed: bool,
}

impl Handoff {
    /// A handoff, and what the session thread is woken on.
    pub fn new() -> (Arc<Handoff>, Receiver<()>) {
        let (wake, woken) = bounded(1);
        let handoff = Arc::new(Handoff {
            state: Mutex::new(State {
                bytes: Vec::with_capacity(FIRST),
                closed: false,
            }),
            armed: AtomicBool::new(true),
            wake,
            last: AtomicUsize::new(FIRST),
        });
        (handoff, woken)
    }

    /// Hands `bytes` over; whether the session thread has more than it should.
    pub(super) fn push(&self, bytes: &[u8]) -> bool {
        let kept = {
            let mut state = self.state.lock();
            state.bytes.extend_from_slice(bytes);
            state.bytes.len()
        };
        self.wake_if_asleep();
        kept > MOST
    }

    pub(super) fn wait_for_room(&self) {
        while self.state.lock().bytes.len() > MOST / 2 {
            std::thread::park_timeout(ROOM_AGAIN);
        }
    }

    pub(super) fn close(&self) {
        self.state.lock().closed = true;
        self.wake_if_asleep();
    }

    fn wake_if_asleep(&self) {
        if self.armed.swap(false, Ordering::SeqCst) {
            let _ = self.wake.try_send(());
        }
    }

    /// Has the next output wake the session thread, as an echo of what it wrote should, even
    /// while output flows and it would otherwise look only `LOOK_AGAIN` later.
    pub fn expect_output(&self) {
        self.armed.store(true, Ordering::SeqCst);
    }

    /// What's been handed over since the last take. Taking nothing, the session thread
    /// goes to sleep until the next output: it's woken for it.
    pub fn take(&self) -> Taken {
        let fresh = Vec::with_capacity(self.last.load(Ordering::Relaxed));
        let mut state = self.state.lock();
        if state.bytes.is_empty() && !state.closed {
            self.armed.store(true, Ordering::SeqCst);
            return Taken {
                bytes: Vec::new(),
                closed: false,
            };
        }
        let taken = Taken {
            bytes: std::mem::replace(&mut state.bytes, fresh),
            closed: state.closed,
        };
        drop(state);
        let last = taken.bytes.len().clamp(FIRST, MOST);
        self.last.store(last, Ordering::Relaxed);
        taken
    }
}

impl Session {
    /// What the reader handed over, in frames of up to `FRAME_BYTES`.
    pub(super) fn take_output(&mut self) {
        let Some(taken) = self.handoff.as_ref().map(|handoff| handoff.take()) else {
            return;
        };
        self.flowing = !taken.bytes.is_empty();
        let bytes = Bytes::from(taken.bytes);
        let mut at = 0;
        while at < bytes.len() {
            let end = (at + FRAME_BYTES).min(bytes.len());
            self.output(&bytes.slice(at..end));
            at = end;
        }
        if taken.closed {
            self.handoff = None;
            self.woken = never();
            self.flowing = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_wakes_a_sleeping_taker_once_and_flows_without_waking_it() {
        let (handoff, woken) = Handoff::new();
        assert!(!handoff.push(b"a"));
        assert!(
            woken.try_recv().is_ok(),
            "the first output wakes the idle taker"
        );
        assert!(!handoff.push(b"b"));
        assert!(
            woken.try_recv().is_err(),
            "output while it's awake doesn't wake it"
        );
        let taken = handoff.take();
        assert_eq!(taken.bytes, b"ab");
        assert!(handoff.take().bytes.is_empty());
        handoff.push(b"c");
        assert!(woken.try_recv().is_ok());
        assert_eq!(handoff.take().bytes, b"c");
    }

    #[test]
    fn output_expected_wakes_the_taker_while_output_flows() {
        let (handoff, woken) = Handoff::new();
        handoff.push(b"flood");
        let _ = woken.try_recv();
        assert_eq!(handoff.take().bytes, b"flood");
        handoff.push(b"more");
        assert!(woken.try_recv().is_err());
        handoff.expect_output();
        handoff.push(b"echo");
        assert!(
            woken.try_recv().is_ok(),
            "the echo of what it wrote wakes it"
        );
    }

    #[test]
    fn the_end_of_the_output_wakes_the_taker_and_says_so() {
        let (handoff, woken) = Handoff::new();
        handoff.push(b"last");
        let _ = woken.try_recv();
        assert_eq!(handoff.take().bytes, b"last");
        assert!(handoff.take().bytes.is_empty());
        handoff.close();
        assert!(woken.try_recv().is_ok());
        let taken = handoff.take();
        assert!(taken.closed && taken.bytes.is_empty());
    }

    #[test]
    fn a_reader_past_the_most_kept_is_held_back() {
        let (handoff, _woken) = Handoff::new();
        let big = vec![0u8; MOST];
        assert!(!handoff.push(&big));
        assert!(
            handoff.push(b"x"),
            "past the most kept, the reader waits for room"
        );
        assert_eq!(handoff.take().bytes.len(), MOST + 1);
    }
}
