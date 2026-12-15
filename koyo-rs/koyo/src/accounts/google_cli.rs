//! Official `agy --print /usage --output-format json` quota reader.
//!
//! Invokes only the resolved `agy` executable reported by `providers.status` with Antigravity
//! CLI's built-in `/usage` slash command (`num_turns: 0`, zero tokens). Never reads OAuth tokens
//! or calls private Google endpoints.

use std::path::Path;
use std::process::{Command, Stdio};

use koyo_accounts::pace::{SUPPRESS_AFTER_RESET_S, WEEKLY_PERIOD_S};
use koyo_accounts::oauth::parse_reset_ts;
use koyo_agent::protocol::limits::{AccountLimits, LimitWindow};
use serde::Deserialize;

use super::google::{GoogleAccount, GoogleQuotaWindow, GoogleUsageReading};
use super::google_statusline::{
    THIRD_PARTY_FIVE_HOURS, THIRD_PARTY_WEEKLY, bucket_window, is_active_third_party,
};
use super::model::{Bar, FIVE_HOURS, FIVE_HOURS_S, Provider, Row, WEEKLY};
use crate::blocking::Blocking;

/// Minimum age before startup, window activation, or opening the Accounts popover re-queries `agy`.
pub const GOOGLE_REFRESH_TTL_S: f64 = 180.0;
/// Minimum spacing between refreshes triggered by finishing Antigravity chat turns.
pub const GOOGLE_TURN_REFRESH_MIN_S: f64 = 30.0;
/// Backoff after a failed or empty `agy --print /usage` invocation.
pub const GOOGLE_RETRY_BACKOFF_S: f64 = 60.0;
/// Hard ceiling passed to `agy --print-timeout` so a stalled network call never lingers.
const PRINT_TIMEOUT: &str = "15s";

#[derive(Debug, Deserialize)]
struct PrintUsageOutput {
    num_turns: Option<u64>,
    command: Option<PrintCommand>,
}

#[derive(Debug, Deserialize)]
struct PrintCommand {
    name: Option<String>,
    data: Option<UsageData>,
}

#[derive(Debug, Deserialize)]
struct UsageData {
    #[serde(default)]
    groups: Vec<UsageGroup>,
}

#[derive(Debug, Deserialize)]
struct UsageGroup {
    #[serde(default)]
    buckets: Vec<UsageBucket>,
}

#[derive(Debug, Deserialize)]
struct UsageBucket {
    id: Option<String>,
    remaining_fraction: Option<f64>,
    reset_time: Option<String>,
}

/// Runs `<executable> --print /usage --output-format json` off the main thread and parses its
/// structured quota windows. It runs in the home folder, as `agy` typed in a new terminal does:
/// it takes the folder it runs in as its workspace, and that is no project of the person's and
/// not Koyo's data folder, where the app works.
pub fn fetch_usage(executable: &Path, _: Blocking<'_>) -> Option<Vec<GoogleQuotaWindow>> {
    let output = Command::new(executable)
        .current_dir(koyo_daemon::home_dir().ok().flatten()?)
        .args([
            "--print",
            "/usage",
            "--output-format",
            "json",
            "--print-timeout",
            PRINT_TIMEOUT,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_usage_output(&output.stdout)
}

/// Parses JSON emitted by `agy --print /usage --output-format json` into ordered quota windows.
pub fn parse_usage_output(raw: &[u8]) -> Option<Vec<GoogleQuotaWindow>> {
    let parsed: PrintUsageOutput = serde_json::from_slice(raw).ok()?;
    if parsed.num_turns.unwrap_or(0) != 0 {
        return None;
    }
    let command = parsed.command?;
    if command.name.as_deref() != Some("usage") {
        return None;
    }
    let data = command.data?;
    let mut slots: [Option<GoogleQuotaWindow>; 4] = [None, None, None, None];
    for group in data.groups {
        for bucket in group.buckets {
            let Some((slot, label, period_s, third_party)) =
                bucket_spec(bucket.id.as_deref().unwrap_or_default())
            else {
                continue;
            };
            let Some(window) = bucket_window(
                label,
                period_s,
                bucket.remaining_fraction,
                bucket.reset_time.as_deref(),
            ) else {
                continue;
            };
            if third_party && !is_active_third_party(&window) {
                continue;
            }
            slots[slot] = Some(window);
        }
    }
    let windows: Vec<GoogleQuotaWindow> = slots.into_iter().flatten().collect();
    (!windows.is_empty()).then_some(windows)
}

fn bucket_spec(id: &str) -> Option<(usize, &'static str, f64, bool)> {
    match id {
        "gemini-weekly" => Some((0, WEEKLY, WEEKLY_PERIOD_S, false)),
        "gemini-5h" => Some((1, FIVE_HOURS, FIVE_HOURS_S, false)),
        "3p-weekly" => Some((2, THIRD_PARTY_WEEKLY, WEEKLY_PERIOD_S, true)),
        "3p-5h" => Some((3, THIRD_PARTY_FIVE_HOURS, FIVE_HOURS_S, true)),
        _ => None,
    }
}

/// Projects a [`GoogleAccount`] and its matched [`GoogleUsageReading`] into a panel [`Row`].
pub(super) fn row_for(account: &GoogleAccount, reading: Option<&GoogleUsageReading>) -> Row {
    let bars = reading
        .map(|reading| {
            reading
                .windows
                .iter()
                .filter(|window| {
                    let third_party =
                        window.label == THIRD_PARTY_WEEKLY || window.label == THIRD_PARTY_FIVE_HOURS;
                    !third_party || is_active_third_party(window)
                })
                .map(|window| {
                    let resets_at = window.resets_at.filter(|ts| *ts > 0.0);
                    Bar {
                        label: window.label.clone().into(),
                        percent: Some(window.used_percent),
                        resets_at,
                        pace: weekly_pace(window, resets_at, reading.measured_at),
                        rolls_every: Some(window.period_s),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Row {
        number: account.id.clone(),
        provider: Provider::Google,
        email: account.display_name().to_owned().into(),
        plan: account
            .plan
            .clone()
            .or_else(|| reading.and_then(|r| r.plan_tier.clone()))
            .map(Into::into),
        in_use: account.active,
        bars,
        measured_at: reading.map(|reading| reading.measured_at),
        key: None,
        expires_at: None,
    }
}

fn weekly_pace(
    window: &GoogleQuotaWindow,
    resets_at: Option<f64>,
    measured_at: f64,
) -> Option<f64> {
    if (window.period_s - WEEKLY_PERIOD_S).abs() > 1.0 {
        return None;
    }
    let remaining = (resets_at? - measured_at).rem_euclid(WEEKLY_PERIOD_S);
    let elapsed = if remaining == 0.0 {
        0.0
    } else {
        WEEKLY_PERIOD_S - remaining
    };
    if elapsed < SUPPRESS_AFTER_RESET_S {
        return None;
    }
    Some((elapsed / WEEKLY_PERIOD_S * 100.0).min(100.0))
}

/// Converts native ACP `AccountLimits` (future `#1968`) into [`GoogleQuotaWindow`] rows.
pub(super) fn windows_from_live(limits: &AccountLimits) -> Vec<GoogleQuotaWindow> {
    let mut windows = Vec::new();
    if let Some(seven_day) = &limits.seven_day {
        windows.push(window_from_limit(WEEKLY, WEEKLY_PERIOD_S, seven_day));
    }
    if let Some(five_hour) = &limits.five_hour {
        windows.push(window_from_limit(FIVE_HOURS, FIVE_HOURS_S, five_hour));
    }
    windows
}

fn window_from_limit(label: &str, period_s: f64, window: &LimitWindow) -> GoogleQuotaWindow {
    GoogleQuotaWindow {
        label: label.to_owned(),
        used_percent: (window.utilization * 100.0).clamp(0.0, 100.0),
        resets_at: parse_reset_ts(Some(&window.resets_at.0)).filter(|ts| *ts > 0.0),
        period_s,
    }
}
