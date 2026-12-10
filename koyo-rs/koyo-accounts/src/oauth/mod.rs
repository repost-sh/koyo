//! Part of the port of claude-swap's `oauth.py` (0fe22a8): a usage reading, as a chat's reply's
//! unified rate-limit windows make one (`headers.rs`), normalised as the usage endpoint's
//! answer is (`usage.rs`), with its reset strings read and drawn (`reset.rs`).
//!
//! Koyo asks no endpoint: a setup-token, which every account is, has only the `user:inference`
//! scope, and the usage and profile endpoints refuse it. Where cswap reads `datetime.now()`, the
//! caller passes `now`.

mod headers;
mod reset;
mod usage;
pub(crate) mod value;

#[cfg(test)]
mod tests;

pub use headers::{LiveLimits, LiveWindow, SEVEN_DAY_OI_MODEL};
pub(crate) use reset::{iso_timestamp, utc_at};
pub use reset::{
    Iso, ResetError, format_countdown, format_reset, parse_iso, parse_reset_ts, reset_clock_string,
};
pub use usage::{InvalidUsageResponse, NormaliseError, build_usage_result};

/// The stamp as the local clock string the reset columns use.
pub fn login_expiry_clock(expires_at: f64, now: f64) -> String {
    match (utc_at(expires_at), utc_at(now)) {
        (Some(at), Some(now)) => reset_clock_string(at, now),
        _ => String::new(),
    }
}
