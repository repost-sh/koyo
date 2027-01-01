//! Official `agy --print /usage --output-format json` quota reader.
//!
//! Invokes only the resolved `agy` executable reported by `ListProviders` with Antigravity
//! CLI's built-in `/usage` slash command (`num_turns: 0`, zero tokens). Never reads OAuth tokens
//! or calls private Google endpoints.

use std::path::Path;

use koyo_agent::limits::{AccountLimits, LimitWindow};
use serde::Deserialize;

use super::google::{GoogleAccount, GoogleUsageReading};
use super::google_statusline::{
    THIRD_PARTY_FIVE_HOURS, THIRD_PARTY_WEEKLY, bucket_window, is_active_third_party,
};
use super::model::{FIVE_HOURS, FIVE_HOURS_S, Provider, Row, WEEKLY, WEEKLY_PERIOD_S};
use super::quota::{QuotaWindow, positive_reset_ts, run_cli_output};
use crate::blocking::Blocking;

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

/// Runs `<executable> usage --json` off the main thread, falling back to
/// `<executable> --print /usage --output-format json` for older `agy` builds, and parses its
/// structured quota windows. It runs in the home folder, as `agy` typed in a new terminal does:
/// it takes the folder it runs in as its workspace, and that is no project of the person's and
/// not Koyo's data folder, where the app works.
pub fn fetch_usage(executable: &Path, may: Blocking<'_>) -> Option<Vec<QuotaWindow>> {
    run_cli_output(executable, &["usage", "--json"], may)
        .and_then(|stdout| parse_usage_output(&stdout))
        .or_else(|| {
            let stdout = run_cli_output(
                executable,
                &[
                    "--print",
                    "/usage",
                    "--output-format",
                    "json",
                    "--print-timeout",
                    PRINT_TIMEOUT,
                ],
                may,
            )?;
            parse_usage_output(&stdout)
        })
}

/// Parses JSON emitted by `agy --print /usage --output-format json` into ordered quota windows.
pub fn parse_usage_output(raw: &[u8]) -> Option<Vec<QuotaWindow>> {
    let parsed: PrintUsageOutput = serde_json::from_slice(raw).ok()?;
    if parsed.num_turns.unwrap_or(0) != 0 {
        return None;
    }
    let command = parsed.command?;
    if command.name.as_deref() != Some("usage") {
        return None;
    }
    let data = command.data?;
    let mut slots: [Option<QuotaWindow>; 4] = [None, None, None, None];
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
    let windows: Vec<QuotaWindow> = slots.into_iter().flatten().collect();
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
                .map(QuotaWindow::to_bar)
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

/// Converts native ACP `AccountLimits` (future `#1968`) into [`QuotaWindow`] rows.
pub(super) fn windows_from_live(limits: &AccountLimits) -> Vec<QuotaWindow> {
    let mut windows = Vec::new();
    if let Some(seven_day) = &limits.seven_day {
        windows.push(window_from_limit(WEEKLY, WEEKLY_PERIOD_S, seven_day));
    }
    if let Some(five_hour) = &limits.five_hour {
        windows.push(window_from_limit(FIVE_HOURS, FIVE_HOURS_S, five_hour));
    }
    windows
}

fn window_from_limit(label: &str, period_s: f64, window: &LimitWindow) -> QuotaWindow {
    QuotaWindow {
        label: label.to_owned(),
        used_percent: (window.utilization * 100.0).clamp(0.0, 100.0),
        resets_at: positive_reset_ts(Some(&window.resets_at.0)),
        period_s,
    }
}
