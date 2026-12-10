//! Port of claude-swap's `pace.py` (0fe22a8): weekly usage pace (issue #125).
//!
//! A weekly window is ahead of pace when more of it is used than the fraction of the week gone
//! so far: 40% used at the 20%-through mark. Only weekly windows (`seven_day` and the per-model
//! bucket): the 5h window resets too fast for pace to mean anything.
//!
//! [`compute_pace`] is pure: it reads a weekly window of a reading and when the reading was heard,
//! `measured_at`. Elapsed time is measured to `measured_at`, not to now, so an old reading is
//! judged at the time it was heard.
//!
//! Left out: `compute_pace`'s keyword arguments, which nothing passes (its rules are the
//! constants here), and `projected_exhaustion_ts` and `will_last_to_reset`, which cswap keeps
//! for scripts only: a constant rate has wide error bars against bursty use and would look
//! falsely precise on screen.

use crate::pool::Window;

/// Weekly windows reset every seven days.
pub const WEEKLY_PERIOD_S: f64 = 7. * 86_400.;

/// No marker this long after a weekly reset: elapsed is tiny, the expected share near zero, and
/// almost any use reads as far ahead, a false alarm.
pub const SUPPRESS_AFTER_RESET_S: f64 = 24. * 3600.;

/// The percentage points over the expected share before a marker shows: below it, "ahead" is
/// ordinary variance. A flat gap also means no marker in the week's last day or so, when the
/// percentage tells the story.
pub const AHEAD_THRESHOLD_PCT: f64 = 15.;

/// One weekly window's pace when its reading was taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaceResult {
    /// The share of the week's budget on-schedule use would be at.
    pub expected_pct: f64,
    pub actual_pct: f64,
    /// The time since this window's cycle started.
    pub elapsed_s: f64,
    /// The window's whole cycle.
    pub period_s: f64,
    /// `actual - expected >= AHEAD_THRESHOLD_PCT`.
    pub ahead: bool,
}

/// The pace of the weekly `window` of a reading heard at `measured_at`, or `None` inside the
/// suppression after a reset, where it wouldn't mean anything.
///
/// `resets_at` is the next reset, the only stamp a reply gives; the cycle's start is found by
/// rolling it by whole periods until it lands at or before `measured_at`, however many cycles
/// stale it is.
pub fn compute_pace(window: Window, measured_at: f64) -> Option<PaceResult> {
    let pct = window.utilization * 100.;
    let remaining = python_mod(window.resets_at - measured_at, WEEKLY_PERIOD_S);
    let elapsed = if remaining == 0. {
        0.
    } else {
        WEEKLY_PERIOD_S - remaining
    };
    if elapsed < SUPPRESS_AFTER_RESET_S {
        return None;
    }
    let expected_pct = (elapsed / WEEKLY_PERIOD_S * 100.).min(100.);
    Some(PaceResult {
        expected_pct,
        actual_pct: pct,
        elapsed_s: elapsed,
        period_s: WEEKLY_PERIOD_S,
        ahead: pct - expected_pct >= AHEAD_THRESHOLD_PCT,
    })
}

/// Python's float `%`: the result takes the divisor's sign.
fn python_mod(left: f64, right: f64) -> f64 {
    let rem = left % right;
    if rem != 0. && (rem < 0.) != (right < 0.) {
        rem + right
    } else if rem == 0. {
        0f64.copysign(right)
    } else {
        rem
    }
}

#[cfg(test)]
mod tests;
