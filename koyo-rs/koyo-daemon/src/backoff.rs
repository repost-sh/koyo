//! The waits between attempts at something that keeps failing: the first, then twice as long
//! each time, up to the longest, and the first again once it worked. One curve for every client
//! that reaches a service or asks a host again, each with its own two numbers.

use std::time::Duration;

/// The waits between attempts while they fail: `first`, then twice as long each time, up to
/// `longest`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backoff {
    first: Duration,
    longest: Duration,
    wait: Duration,
}

impl Backoff {
    /// Waits from `first` up to `longest`, none yet waited.
    pub const fn new(first: Duration, longest: Duration) -> Backoff {
        Backoff {
            first,
            longest,
            wait: first,
        }
    }

    /// The first wait, and the wait after an attempt that worked.
    pub const fn first(&self) -> Duration {
        self.first
    }

    /// The wait before the next attempt; the one after is longer.
    pub fn next_wait(&mut self) -> Duration {
        let wait = self.wait;
        self.wait = (wait.saturating_mul(2)).min(self.longest);
        wait
    }

    /// Starts over: the next wait is the first.
    pub fn reset(&mut self) {
        self.wait = self.first;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_waits_double_up_to_the_longest_and_start_over() {
        let mut backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(5));
        let waits: Vec<u64> = (0..5).map(|_| backoff.next_wait().as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 5, 5]);
        backoff.reset();
        assert_eq!(backoff.next_wait(), Duration::from_secs(1));
    }
}
