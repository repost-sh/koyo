//! Shared local-CLI quota window model, refresh gating, and subprocess runner for passive
//! provider usage readers (`google*`, `grok*`).

use std::path::Path;
use std::process::{Command, Stdio};

use koyo_accounts::oauth::parse_reset_ts;
use serde::{Deserialize, Serialize};

use super::model::{Bar, WEEKLY_PERIOD_S};
use crate::blocking::Blocking;

/// Minimum age before startup, window activation, or opening the Accounts popover refreshes usage.
pub(super) const REFRESH_TTL_S: f64 = 180.0;
/// Minimum spacing between refreshes triggered by finishing a chat turn.
pub(super) const TURN_REFRESH_MIN_S: f64 = 30.0;
/// Backoff after a failed or empty usage refresh attempt.
pub(super) const RETRY_BACKOFF_S: f64 = 60.0;
/// Freshness window (seconds) within which an identical reading skips rewriting disk.
pub const SAME_READING_FRESH_S: f64 = 60.0;

fn default_period_s() -> f64 {
    WEEKLY_PERIOD_S
}

/// One rolling quota window captured from a local CLI or billing endpoint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub label: String,
    pub used_percent: f64,
    pub resets_at: Option<f64>,
    #[serde(default = "default_period_s")]
    pub period_s: f64,
}

impl QuotaWindow {
    /// Projects this quota window into a panel [`Bar`].
    pub fn to_bar(&self) -> Bar {
        Bar {
            label: self.label.clone().into(),
            percent: Some(self.used_percent),
            resets_at: self.resets_at.filter(|ts| *ts > 0.0),
            rolls_every: Some(self.period_s),
        }
    }
}

/// Tracks in-flight status and retry backoff for a local quota fetcher.
#[derive(Default)]
pub(super) struct QuotaRefreshGate {
    refreshing: bool,
    last_attempt_at: Option<f64>,
}

impl QuotaRefreshGate {
    /// Claims a refresh slot when outside tests/visual-checks, idle, past backoff, and missing or
    /// older than `max_age_s`. Returns the current timestamp when the caller should start fetching.
    pub(super) fn try_begin(&mut self, measured_at: Option<f64>, max_age_s: f64) -> Option<f64> {
        if cfg!(test) || cfg!(feature = "visual-check") || self.refreshing {
            return None;
        }
        let now_s = super::now();
        let backoff = RETRY_BACKOFF_S.min(max_age_s);
        if self.last_attempt_at.is_some_and(|at| now_s - at < backoff) {
            return None;
        }
        if measured_at.is_some_and(|at| now_s - at < max_age_s) {
            return None;
        }
        self.refreshing = true;
        self.last_attempt_at = Some(now_s);
        Some(now_s)
    }

    pub(super) fn finish(&mut self) {
        self.refreshing = false;
    }
}

/// Parses an RFC 3339 reset timestamp, ignoring Go's zero epoch (`<= 0`).
pub(super) fn positive_reset_ts(raw: Option<&str>) -> Option<f64> {
    parse_reset_ts(raw).filter(|ts| *ts > 0.0)
}

/// Runs `executable` with `args` in the user's home directory off the main thread and returns
/// stdout on success.
pub(super) fn run_cli_output(
    executable: &Path,
    args: &[&str],
    _: Blocking<'_>,
) -> Option<Vec<u8>> {
    let home = koyo_daemon::home_dir().ok().flatten()?;
    let output = Command::new(executable)
        .current_dir(home)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}
