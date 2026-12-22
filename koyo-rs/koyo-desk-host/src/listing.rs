//! When the host asks `ScreenCaptureKit` what can be captured (`capture`): for the windows that
//! have no stream yet, one listing at a time.

use std::time::{Duration, Instant};

/// How long `ScreenCaptureKit` gets to list what can be captured before it's asked again.
const ASKS_AGAIN_AFTER: Duration = Duration::from_secs(3);

/// When `ScreenCaptureKit` is asked to list what can be captured, for the windows that have no
/// stream yet.
#[derive(Default)]
pub struct Listing {
    /// The windows a listing that hasn't answered yet was asked for, and when it was asked.
    wanted: Option<Vec<u32>>,
    asked: Option<Instant>,
    /// The windows the last listing was asked for and didn't have: one that shares nothing.
    /// They're asked for again after a while, not at once.
    lacked: Vec<u32>,
}

impl Listing {
    /// Whether to ask now, with `missing` the windows that have no stream: for one the last
    /// listing wasn't asked for, or again after a while.
    pub fn due(&mut self, missing: Vec<u32>, now: Instant) -> bool {
        let again = (self.asked).is_none_or(|asked| now.duration_since(asked) > ASKS_AGAIN_AFTER);
        if again {
            self.wanted = None;
        }
        let news = missing.iter().any(|id| !self.lacked.contains(id));
        if missing.is_empty() || self.wanted.is_some() || !(news || again) {
            return false;
        }
        self.wanted = Some(missing);
        self.asked = Some(now);
        true
    }

    /// A listing came: the windows it was asked for that still have no stream, by `running`,
    /// it lacked.
    pub fn answered(&mut self, running: impl Fn(u32) -> bool) {
        let wanted = self.wanted.take().unwrap_or_default();
        self.lacked = wanted.into_iter().filter(|id| !running(*id)).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_with_no_stream_is_asked_for_again_after_a_while() {
        let (mut listing, start) = (Listing::default(), Instant::now());
        assert!(listing.due(vec![7], start));
        assert!(!listing.due(vec![7], start), "one listing at a time");
        listing.answered(|_| false);
        assert!(!listing.due(vec![7], start), "it lacked that one: not at once");
        assert!(listing.due(vec![7, 8], start), "a new window is");
        listing.answered(|id| id == 8);
        assert!(listing.due(vec![7], start + ASKS_AGAIN_AFTER * 2));
        assert!(!listing.due(Vec::new(), start + ASKS_AGAIN_AFTER * 9), "none missing");
    }
}
