//! Tests translated from claude-swap's `tests/test_oauth.py` (0fe22a8), named after cswap's;
//! `datetime.now` patches become the `now` passed in. And a chat's reply's windows made a
//! reading.

mod live;
mod usage;

use chrono::{TimeZone as _, Utc};
use serde_json::Value;

/// Epoch seconds of a UTC time.
pub(super) fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> f64 {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, s)
        .unwrap()
        .timestamp() as f64
}

/// cswap's `fixed_now`: 2026-03-23 12:00 UTC.
pub(super) fn fixed_now() -> f64 {
    utc(2026, 3, 23, 12, 0, 0)
}

/// The number at `path` of a JSON value, for asserting on usage readings.
pub(super) fn num(value: &Value, path: &[&str]) -> Option<f64> {
    path.iter()
        .try_fold(value, |at, key| at.get(*key))
        .and_then(Value::as_f64)
}
