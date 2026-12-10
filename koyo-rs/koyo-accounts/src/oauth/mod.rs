//! Part of the port of claude-swap's `oauth.py` (0fe22a8): reset times read and drawn
//! (`reset.rs`). Where cswap reads `datetime.now()`, the caller passes `now`.
//!
//! Koyo asks no endpoint: a setup-token, which every account is, has only the `user:inference`
//! scope, and the usage and profile endpoints refuse it. An account's usage is what its chats'
//! replies say (`crate::pool::PoolUsage`).

mod reset;

pub(crate) use reset::utc_at;
pub use reset::{Iso, format_countdown, parse_iso, parse_reset_ts, reset_clock_string};

/// The stamp as the local clock string the reset columns use.
pub fn login_expiry_clock(expires_at: f64, now: f64) -> String {
    match (utc_at(expires_at), utc_at(now)) {
        (Some(at), Some(now)) => reset_clock_string(at, now),
        _ => String::new(),
    }
}
