//! Edge adapter for Antigravity CLI's official `statusLine` hook
//! (`antigravity.google/docs/cli/statusline`): `koyo antigravity-statusline` reads the JSON
//! payload `agy` pipes on `stdin`, atomically updates `<data_dir>/google-usage.json`, and
//! chains any prior user `statusLine` command if one was saved when Koyo's hook was enabled.
//! Never touches Google OAuth tokens or calls private endpoints.

use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use koyo_accounts::pace::WEEKLY_PERIOD_S;
use koyo_accounts::oauth::parse_reset_ts;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::google::{
    GOOGLE_USAGE_FILE, GoogleQuotaWindow, GoogleUsageCache, GoogleUsageReading,
    SAME_READING_FRESH_S, cache_key,
};
use super::model::{FIVE_HOURS, FIVE_HOURS_S, WEEKLY};
use crate::blocking::Blocking;
use crate::kept_file;
use crate::settings;

/// Subcommand invoked by `agy`'s `statusLine` hook (`koyo antigravity-statusline`).
pub const ANTIGRAVITY_STATUSLINE: &str = "antigravity-statusline";
/// Saved prior user `statusLine` entry to chain through and restore on disable.
pub const STATUSLINE_CHAIN_FILE: &str = "antigravity-statusline-chain.json";
/// Cap on `stdin` read from the `statusLine` pipe.
const MAX_STDIN_BYTES: u64 = 1024 * 1024;
pub(super) const THIRD_PARTY_WEEKLY: &str = "3P 7d";
pub(super) const THIRD_PARTY_FIVE_HOURS: &str = "3P 5h";

#[derive(Debug, Deserialize)]
struct StatusLineInput {
    email: Option<String>,
    plan_tier: Option<String>,
    quota: Option<StatusLineQuota>,
}

#[derive(Debug, Deserialize)]
struct StatusLineQuota {
    #[serde(rename = "gemini-weekly")]
    gemini_weekly: Option<StatusLineBucket>,
    #[serde(rename = "gemini-5h")]
    gemini_5h: Option<StatusLineBucket>,
    #[serde(rename = "3p-weekly")]
    third_party_weekly: Option<StatusLineBucket>,
    #[serde(rename = "3p-5h")]
    third_party_5h: Option<StatusLineBucket>,
}

#[derive(Debug, Deserialize)]
struct StatusLineBucket {
    remaining_fraction: Option<f64>,
    reset_time: Option<String>,
}

/// Entrypoint for `koyo antigravity-statusline`.
pub fn cli_main(may: Blocking<'_>) -> ExitCode {
    let mut raw = Vec::new();
    let mut reader = io::stdin().take(MAX_STDIN_BYTES);
    if reader.read_to_end(&mut raw).is_err() {
        return ExitCode::SUCCESS;
    }
    if let Some(data_dir) = settings::data_dir() {
        let usage_path = data_dir.join(GOOGLE_USAGE_FILE);
        record_statusline_payload(&raw, &usage_path, super::now(), may);
        let chain_path = data_dir.join(STATUSLINE_CHAIN_FILE);
        forward_chained(&raw, &chain_path, may);
    }
    ExitCode::SUCCESS
}

/// Parses an official `agy` `statusLine` JSON payload into `(cache_key, reading)`.
pub fn parse_statusline_payload(raw: &[u8], now: f64) -> Option<(String, GoogleUsageReading)> {
    let input: StatusLineInput = serde_json::from_slice(raw).ok()?;
    let email = input
        .email
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    let plan_tier = input
        .plan_tier
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    let windows = input
        .quota
        .as_ref()
        .map(windows_from_quota)
        .unwrap_or_default();
    if email.is_none() && plan_tier.is_none() && windows.is_empty() {
        return None;
    }
    let key = cache_key(email.as_deref());
    Some((
        key,
        GoogleUsageReading {
            email,
            plan_tier,
            measured_at: now,
            windows,
        },
    ))
}

fn windows_from_quota(quota: &StatusLineQuota) -> Vec<GoogleQuotaWindow> {
    let entries = [
        (WEEKLY, WEEKLY_PERIOD_S, false, quota.gemini_weekly.as_ref()),
        (FIVE_HOURS, FIVE_HOURS_S, false, quota.gemini_5h.as_ref()),
        (
            THIRD_PARTY_WEEKLY,
            WEEKLY_PERIOD_S,
            true,
            quota.third_party_weekly.as_ref(),
        ),
        (
            THIRD_PARTY_FIVE_HOURS,
            FIVE_HOURS_S,
            true,
            quota.third_party_5h.as_ref(),
        ),
    ];
    entries
        .into_iter()
        .filter_map(|(label, period_s, third_party, bucket)| {
            let bucket = bucket?;
            let window = bucket_window(
                label,
                period_s,
                bucket.remaining_fraction,
                bucket.reset_time.as_deref(),
            )?;
            (!third_party || is_active_third_party(&window)).then_some(window)
        })
        .collect()
}

/// Converts a `remaining_fraction` + optional RFC 3339 `reset_time` into a [`GoogleQuotaWindow`],
/// ignoring Go's zero epoch (`1970-01-01T00:00:00Z` / `<= 0`).
pub(super) fn bucket_window(
    label: &str,
    period_s: f64,
    remaining_fraction: Option<f64>,
    reset_time: Option<&str>,
) -> Option<GoogleQuotaWindow> {
    let remaining = remaining_fraction?;
    if !remaining.is_finite() {
        return None;
    }
    let used_percent = (1.0 - remaining.clamp(0.0, 1.0)) * 100.0;
    let resets_at = parse_reset_ts(reset_time).filter(|ts| *ts > 0.0);
    Some(GoogleQuotaWindow {
        label: label.to_owned(),
        used_percent,
        resets_at,
        period_s,
    })
}

/// Whether a third-party bucket has recorded usage or an active reset window worth displaying.
pub(super) fn is_active_third_party(window: &GoogleQuotaWindow) -> bool {
    window.used_percent > 0.0 || window.resets_at.is_some_and(|ts| ts > 0.0)
}

/// Reads `raw`, merges it into `usage_path`, and writes atomically unless an identical reading
/// was recorded within [`SAME_READING_FRESH_S`]. Returns whether the cache was updated.
pub fn record_statusline_payload(
    raw: &[u8],
    usage_path: &Path,
    now: f64,
    may: Blocking<'_>,
) -> bool {
    let Some((key, reading)) = parse_statusline_payload(raw, now) else {
        return false;
    };
    let mut cache: GoogleUsageCache = kept_file::read(usage_path, may).unwrap_or_default();
    if let Some(prev) = cache.accounts.get(&key)
        && prev.same_values(&reading)
        && (now - prev.measured_at) < SAME_READING_FRESH_S
    {
        return false;
    }
    cache.accounts.insert(key, reading);
    let Some(bytes) = kept_file::encode(&cache) else {
        return false;
    };
    kept_file::try_write_atomic(usage_path, &bytes, may).is_ok()
}

fn forward_chained(raw: &[u8], chain_path: &Path, may: Blocking<'_>) {
    let Some(saved): Option<Value> = kept_file::read(chain_path, may) else {
        return;
    };
    let Some(command) = status_line_command(&saved)
        .filter(|command| !command.contains(ANTIGRAVITY_STATUSLINE))
    else {
        return;
    };
    let Ok(mut child) = Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(raw);
    }
    let _ = child.wait();
}

/// Path to `agy`'s CLI settings file (`~/.gemini/antigravity-cli/settings.json`).
pub fn agy_settings_path() -> Option<PathBuf> {
    koyo_daemon::home_dir().ok().flatten().map(|home| {
        home.join(".gemini")
            .join("antigravity-cli")
            .join("settings.json")
    })
}

/// Whether `settings_path` currently invokes `koyo antigravity-statusline`.
pub fn is_statusline_enabled(settings_path: &Path, may: Blocking<'_>) -> bool {
    let Some(value): Option<Value> = kept_file::read(settings_path, may) else {
        return false;
    };
    value
        .get("statusLine")
        .is_some_and(status_line_is_koyo)
}

/// Whether `settings_path`'s `statusLine` already matches the exact command for `koyo_exe`
/// (including `type: "command"` and `KOYO_DATA_DIR` when overridden for side-by-side builds).
pub fn is_statusline_current(settings_path: &Path, koyo_exe: &Path, may: Blocking<'_>) -> bool {
    let Some(value): Option<Value> = kept_file::read(settings_path, may) else {
        return false;
    };
    let expected = statusline_command(koyo_exe);
    value.get("statusLine").is_some_and(|entry| {
        entry.get("type").and_then(Value::as_str) == Some("command")
            && status_line_command(entry) == Some(expected.as_str())
    })
}

fn statusline_command(koyo_exe: &Path) -> String {
    let base = format!("{} {ANTIGRAVITY_STATUSLINE}", shell_quote(koyo_exe));
    match std::env::var_os("KOYO_DATA_DIR") {
        Some(dir) if !dir.is_empty() => {
            format!("KOYO_DATA_DIR={} {base}", shell_quote(Path::new(&dir)))
        }
        _ => base,
    }
}

fn status_line_command(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value.get("command").and_then(Value::as_str))
}

fn status_line_is_koyo(value: &Value) -> bool {
    status_line_command(value).is_some_and(|text| text.contains(ANTIGRAVITY_STATUSLINE))
}

/// Enables or disables Koyo's passive `statusLine` hook in `agy`'s `settings.json`,
/// preserving and restoring any prior user `statusLine` command in `chain_path`.
pub fn set_statusline_enabled(
    enabled: bool,
    koyo_exe: Option<&Path>,
    settings_path: &Path,
    chain_path: &Path,
    may: Blocking<'_>,
) -> Result<(), String> {
    let mut root = read_json_map(settings_path, may)?;
    if enabled {
        let exe = koyo_exe.ok_or_else(|| "missing koyo executable path".to_owned())?;
        if let Some(existing) = root.get("statusLine").filter(|val| !status_line_is_koyo(val)) {
            let bytes = serde_json::to_vec_pretty(existing).map_err(|err| err.to_string())?;
            kept_file::try_write_atomic(chain_path, &bytes, may).map_err(|err| err.to_string())?;
        }
        let command = statusline_command(exe);
        root.insert(
            "statusLine".to_owned(),
            json!({ "type": "command", "command": command, "stack_with_default": true }),
        );
    } else if let Some(saved) = kept_file::read::<Value>(chain_path, may) {
        root.insert("statusLine".to_owned(), saved);
        let _ = fs::remove_file(chain_path);
    } else if root.get("statusLine").is_some_and(status_line_is_koyo) {
        root.remove("statusLine");
    } else {
        return Ok(());
    }
    let mut bytes =
        serde_json::to_vec_pretty(&Value::Object(root)).map_err(|err| err.to_string())?;
    bytes.push(b'\n');
    kept_file::try_write_atomic(settings_path, &bytes, may).map_err(|err| err.to_string())
}

fn read_json_map(path: &Path, _: Blocking<'_>) -> Result<Map<String, Value>, String> {
    let raw = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => return Err(error.to_string()),
    };
    let parsed: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
    match parsed {
        Value::Object(map) => Ok(map),
        _ => Err(format!("{} isn't a JSON object", path.display())),
    }
}

/// POSIX single-quoted shell escaping for executable and directory paths.
pub fn shell_quote(path: &Path) -> String {
    let text = path.to_string_lossy();
    format!("'{}'", text.replace('\'', "'\\''"))
}
