//! Grok (`SpaceXSI`) account usage fetcher, mirroring Orca's dual strategy:
//! 1. `grok usage --json` for Cursor-issued ("Grok Build 2.0") sign-ins or when available.
//! 2. `https://cli-chat-proxy.grok.com/v1/billing?format=credits` (with `/billing` fallback)
//!    authenticated by the local `~/.grok/auth.json` OIDC session, passing the bearer token over
//!    `curl`'s stdin (`-K -`) so credentials never appear in process arguments.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use koyo_accounts::oauth::parse_reset_ts;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::grok_billing::{parse_billing_config, reading_from_credits, reading_from_fallback};
use super::model::{WEEKLY, WEEKLY_PERIOD_S};
use super::quota::{QuotaWindow, positive_reset_ts, run_cli_output};
use crate::blocking::Blocking;

pub(super) const MONTHLY: &str = "30 days";
pub(super) const MONTHLY_PERIOD_S: f64 = 30.0 * 86_400.0;
const DEFAULT_BILLING_BASE: &str = "https://cli-chat-proxy.grok.com/v1";
const XAI_TOKEN_AUTH: &str = "xai-grok-cli";
const XAI_ISSUER: &str = "https://auth.x.ai";
const CURSOR_SESSION_KEY: &str = "cursor::session";
const TOKEN_FRESH_SKEW_S: f64 = 30.0;
const BILLING_MAX_BYTES: &str = "262144";

/// Cached non-secret usage reading for the active Grok account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GrokUsageReading {
    pub email: Option<String>,
    pub plan: Option<String>,
    pub measured_at: f64,
    #[serde(default)]
    pub windows: Vec<QuotaWindow>,
}

impl GrokUsageReading {
    /// Whether `other` carries identical identity, plan, and quota windows.
    pub fn same_values(&self, other: &Self) -> bool {
        self.email == other.email && self.plan == other.plan && self.windows == other.windows
    }
}

#[derive(Clone, Debug, PartialEq)]
struct GrokAuthSession {
    access_token: String,
    user_id: Option<String>,
    email: Option<String>,
    expires_at_s: Option<f64>,
}

impl GrokAuthSession {
    fn is_fresh(&self, now_s: f64) -> bool {
        self.expires_at_s
            .is_none_or(|exp| exp > now_s + TOKEN_FRESH_SKEW_S)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct ResolvedAuth {
    session: GrokAuthSession,
    cursor_issued: bool,
    fresh_cursor: Option<GrokAuthSession>,
}

#[derive(Debug, Deserialize)]
struct RawAuthEntry {
    key: Option<String>,
    user_id: Option<String>,
    email: Option<String>,
    expires_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliUsageOutput {
    plan: Option<String>,
    period: Option<String>,
    used_percent: f64,
    resets_at: Option<String>,
}

/// Fetches the active Grok account's usage off the main thread.
pub fn fetch_usage(
    executable: Option<&Path>,
    now_s: f64,
    may: Blocking<'_>,
) -> Option<GrokUsageReading> {
    let auth_path = grok_auth_path()?;
    let raw = std::fs::read_to_string(auth_path).ok()?;
    let auth = parse_auth_json(&raw, now_s)?;

    let cli_session = if auth.cursor_issued {
        Some(&auth.session)
    } else {
        auth.fresh_cursor.as_ref()
    };
    if let Some(cli_session) = cli_session {
        if let Some(exe) = executable
            && let Some(reading) = run_cli_usage(exe, cli_session, now_s, may)
        {
            return Some(reading);
        }
        if auth.cursor_issued {
            return None;
        }
    }

    if !auth.session.is_fresh(now_s) {
        return None;
    }

    let base = billing_base_url();
    let credits_url = format!("{base}/billing?format=credits");
    let credits_body = curl_billing(&credits_url, &auth.session, may)?;
    let credits_config = parse_billing_config(&credits_body)?;
    if let Some(reading) = reading_from_credits(&credits_config, auth.session.email.as_deref(), now_s)
    {
        return Some(reading);
    }

    let plain_url = format!("{base}/billing");
    let plain_body = curl_billing(&plain_url, &auth.session, may)?;
    let plain_config = parse_billing_config(&plain_body)?;
    reading_from_fallback(
        &credits_config,
        &plain_config,
        auth.session.email.as_deref(),
        now_s,
    )
}

pub(super) fn clean_text(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn grok_auth_path() -> Option<PathBuf> {
    if let Ok(grok_home) = std::env::var("GROK_HOME") {
        let trimmed = grok_home.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("auth.json"));
        }
    }
    let home = koyo_daemon::home_dir().ok().flatten()?;
    Some(home.join(".grok").join("auth.json"))
}

fn billing_base_url() -> String {
    std::env::var("GROK_CLI_CHAT_PROXY_BASE_URL")
        .ok()
        .map(|url| url.trim().trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| DEFAULT_BILLING_BASE.to_owned())
}

fn parse_auth_json(raw: &str, now_s: f64) -> Option<ResolvedAuth> {
    let entries: HashMap<String, Value> = serde_json::from_str(raw).ok()?;
    let mut saw_xai = false;
    let mut xai_fallback: Option<GrokAuthSession> = None;
    let mut other_session: Option<GrokAuthSession> = None;
    let mut cursor_session: Option<GrokAuthSession> = None;

    for (key, value) in entries {
        let is_xai = key == XAI_ISSUER
            || key
                .strip_prefix(XAI_ISSUER)
                .is_some_and(|rest| rest.starts_with("::"));
        saw_xai |= is_xai;
        let Ok(entry) = serde_json::from_value::<RawAuthEntry>(value) else {
            continue;
        };
        let Some(token) = entry.key.filter(|token| !token.is_empty()) else {
            continue;
        };
        let session = GrokAuthSession {
            access_token: token,
            user_id: entry.user_id.filter(|id| !id.trim().is_empty()),
            email: entry.email.filter(|email| !email.trim().is_empty()),
            expires_at_s: parse_reset_ts(entry.expires_at.as_deref()),
        };
        if key == CURSOR_SESSION_KEY {
            cursor_session = Some(session);
        } else if is_xai {
            if session.is_fresh(now_s) {
                return Some(ResolvedAuth {
                    session,
                    cursor_issued: false,
                    fresh_cursor: None,
                });
            }
            if xai_fallback.is_none() {
                xai_fallback = Some(session);
            }
        } else if other_session.is_none() {
            other_session = Some(session);
        }
    }

    let primary = xai_fallback.or_else(|| (!saw_xai).then_some(other_session).flatten());
    if let Some(session) = primary {
        let fresh_cursor = (!session.is_fresh(now_s))
            .then_some(cursor_session)
            .flatten()
            .filter(|cursor| cursor.is_fresh(now_s));
        return Some(ResolvedAuth {
            session,
            cursor_issued: false,
            fresh_cursor,
        });
    }
    cursor_session.map(|session| ResolvedAuth {
        session,
        cursor_issued: true,
        fresh_cursor: None,
    })
}

fn run_cli_usage(
    executable: &Path,
    session: &GrokAuthSession,
    now_s: f64,
    may: Blocking<'_>,
) -> Option<GrokUsageReading> {
    let stdout = run_cli_output(executable, &["usage", "--json"], may)?;
    parse_cli_usage(&stdout, session.email.as_deref(), now_s)
}

fn parse_cli_usage(raw: &[u8], email: Option<&str>, now_s: f64) -> Option<GrokUsageReading> {
    let text = std::str::from_utf8(raw).ok()?.trim();
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    let parsed: CliUsageOutput = serde_json::from_str(text.get(start..=end)?).ok()?;
    if !parsed.used_percent.is_finite() {
        return None;
    }
    let monthly = parsed
        .period
        .as_deref()
        .is_some_and(|period| period.trim().eq_ignore_ascii_case("monthly"));
    let (label, period_s) = if monthly {
        (MONTHLY.to_owned(), MONTHLY_PERIOD_S)
    } else {
        (WEEKLY.to_owned(), WEEKLY_PERIOD_S)
    };
    let window = QuotaWindow {
        label,
        used_percent: parsed.used_percent.clamp(0.0, 100.0),
        resets_at: positive_reset_ts(parsed.resets_at.as_deref()),
        period_s,
    };
    Some(GrokUsageReading {
        email: email.map(str::to_owned),
        plan: clean_text(parsed.plan.as_deref()),
        measured_at: now_s,
        windows: vec![window],
    })
}

fn curl_billing(url: &str, session: &GrokAuthSession, _: Blocking<'_>) -> Option<Vec<u8>> {
    let mut config = format!(
        "header = \"Authorization: Bearer {}\"\nheader = \"X-XAI-Token-Auth: {XAI_TOKEN_AUTH}\"\nheader = \"Accept: application/json\"\n",
        escape_curl_value(&session.access_token)
    );
    if let Some(user_id) = session.user_id.as_deref() {
        let _ = writeln!(config, "header = \"x-userid: {}\"", escape_curl_value(user_id));
    }
    let mut child = Command::new("/usr/bin/curl")
        .arg("--disable")
        .args(["--fail", "--silent", "--show-error"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "10", "--max-time", "10"])
        .args(["--max-filesize", BILLING_MAX_BYTES])
        .args(["--config", "-", "--url", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(config.as_bytes()).ok()?;
    }
    let output = child.wait_with_output().ok()?;
    output.status.success().then_some(output.stdout)
}

fn escape_curl_value(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_usage_json_for_weekly_and_monthly() {
        let raw = br#"{"plan":"SuperGrok","period":"weekly","usedPercent":42.5,"resetsAt":"2027-01-06T06:17:54Z"}"#;
        let reading = parse_cli_usage(raw, Some("dev@example.com"), 1_800_000_000.0).unwrap();
        assert_eq!(reading.plan.as_deref(), Some("SuperGrok"));
        assert_eq!(reading.windows[0].label, WEEKLY);
        assert!((reading.windows[0].used_percent - 42.5).abs() < 1e-6);
    }

    #[test]
    fn selects_fresh_xai_oidc_entry_ahead_of_cursor_session() {
        let raw = r#"{
          "cursor::session": { "key": "cur", "email": "cursor@example.com" },
          "https://auth.x.ai::client-1": {
            "key": "xai-tok",
            "user_id": "u1",
            "email": "dev@example.com",
            "expires_at": "2099-01-01T00:00:00Z"
          }
        }"#;
        let resolved = parse_auth_json(raw, 1_800_000_000.0).unwrap();
        assert!(!resolved.cursor_issued);
        assert_eq!(resolved.session.access_token, "xai-tok");
        assert_eq!(resolved.session.email.as_deref(), Some("dev@example.com"));
    }
}
