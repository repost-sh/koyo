//! Manual Google Antigravity account profiles (`<data_dir>/google-accounts.json`) and passive
//! quota cache data model (`google_statusline.rs` adapts `agy`'s `statusLine` CLI into this).
//!
//! Stores only non-secret profile metadata (id, label, email, auth method, plan, active flag).
//! Never reads Google OAuth tokens, never polls private Google endpoints, and never participates
//! in Claude's `Auto-switch` engine.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui_kit::Task;
use koyo_accounts::pace::WEEKLY_PERIOD_S;
use koyo_accounts::poll_policy;
use koyo_agent::protocol::limits::{AccountLimits, LimitWindow};
use koyo_agent::protocol::methods::{AntigravityAuthMethod, AntigravityProfileConfig};
use serde::{Deserialize, Serialize};

use super::google_statusline::{
    STATUSLINE_CHAIN_FILE, agy_settings_path, is_statusline_enabled, shell_quote,
};
use super::model::{Bar, FIVE_HOURS, FIVE_HOURS_S, Provider, Row, WEEKLY};
use crate::blocking::Blocking;
use crate::kept_file;

/// File name under Koyo's data directory holding non-secret Google profile metadata.
pub const GOOGLE_ACCOUNTS_FILE: &str = "google-accounts.json";
/// Passive Google quota cache under Koyo's data directory.
pub const GOOGLE_USAGE_FILE: &str = "google-usage.json";
/// Identifier of the default system `~/.gemini` login.
pub const SYSTEM_PROFILE_ID: &str = "system";
/// Fallback cache key when `statusLine` JSON omits `email`.
pub const DEFAULT_EMAIL_KEY: &str = "default";
/// Freshness window (seconds) within which an identical quota reading skips rewriting disk.
pub const SAME_READING_FRESH_S: f64 = 60.0;
const SYSTEM_LABEL: &str = "Default (~/.gemini)";
const PROFILES_SUBDIR: [&str; 3] = ["agents", "antigravity", "profiles"];

fn default_period_s() -> f64 {
    WEEKLY_PERIOD_S
}

/// Cached passive quota readings for Google accounts, keyed by lowercase email or `"default"`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GoogleUsageCache {
    #[serde(default)]
    pub accounts: BTreeMap<String, GoogleUsageReading>,
}

/// One passive quota reading captured from `agy`'s `statusLine` or native ACP metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoogleUsageReading {
    pub email: Option<String>,
    pub plan_tier: Option<String>,
    pub measured_at: f64,
    #[serde(default)]
    pub windows: Vec<GoogleQuotaWindow>,
}

impl GoogleUsageReading {
    /// Whether `other` carries the exact same email, plan tier, and quota windows.
    pub fn same_values(&self, other: &Self) -> bool {
        self.email == other.email
            && self.plan_tier == other.plan_tier
            && self.windows == other.windows
    }
}

/// One quota window inside a [`GoogleUsageReading`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoogleQuotaWindow {
    pub label: String,
    pub used_percent: f64,
    pub resets_at: Option<f64>,
    #[serde(default = "default_period_s")]
    pub period_s: f64,
}

/// Normalizes an optional email into the cache key used in [`GoogleUsageCache`].
pub fn cache_key(email: Option<&str>) -> String {
    email
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map_or_else(|| DEFAULT_EMAIL_KEY.to_owned(), str::to_lowercase)
}

/// Non-secret metadata for one manually managed Google Antigravity profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoogleAccount {
    pub id: String,
    pub label: String,
    pub email: Option<String>,
    #[serde(default)]
    pub auth_method: Option<AntigravityAuthMethod>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub active: bool,
}

impl GoogleAccount {
    /// Whether this entry represents the user's default `~/.gemini` login.
    pub fn is_system(&self) -> bool {
        self.id == SYSTEM_PROFILE_ID
    }

    /// Human-readable primary display name: email if known, else profile label.
    pub fn display_name(&self) -> &str {
        self.email.as_deref().unwrap_or(&self.label)
    }

    /// Secondary line shown in Settings → Accounts.
    pub fn subtitle(&self) -> String {
        let origin = if self.is_system() {
            SYSTEM_LABEL
        } else {
            "Isolated profile"
        };
        let parts = [
            self.plan.as_deref(),
            Some(origin),
            self.active.then_some("active"),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

/// Persisted list of manual Google Antigravity accounts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoogleStore {
    #[serde(default)]
    pub accounts: Vec<GoogleAccount>,
}

/// Filesystem paths owned by [`GoogleState`], overridden in unit tests.
#[derive(Clone, Debug)]
pub struct GooglePaths {
    pub accounts: PathBuf,
    pub usage: PathBuf,
    pub profiles: PathBuf,
    pub agy_settings: Option<PathBuf>,
    pub chain: PathBuf,
}

impl GooglePaths {
    pub fn from_data_dir(data_dir: &Path) -> Self {
        let mut profiles = data_dir.to_path_buf();
        for part in PROFILES_SUBDIR {
            profiles.push(part);
        }
        GooglePaths {
            accounts: data_dir.join(GOOGLE_ACCOUNTS_FILE),
            usage: data_dir.join(GOOGLE_USAGE_FILE),
            profiles,
            agy_settings: agy_settings_path(),
            chain: data_dir.join(STATUSLINE_CHAIN_FILE),
        }
    }
}

/// Loaded startup snapshot read off the main thread.
#[derive(Clone, Debug, Default)]
pub struct GoogleLoaded {
    pub store: GoogleStore,
    pub usage: GoogleUsageCache,
    pub statusline_enabled: bool,
    pub usage_modified: Option<SystemTime>,
}

/// In-memory state for manual Google accounts and their passive quota readings.
#[derive(Default)]
pub struct GoogleState {
    pub paths: Option<GooglePaths>,
    pub loaded: bool,
    pub store: GoogleStore,
    pub usage: GoogleUsageCache,
    pub statusline_enabled: bool,
    /// Last Google-specific message shown in Settings → Accounts (separate from Claude's `said`).
    pub said: Option<String>,
    next_id: u64,
    pub(super) watching: Option<Task<()>>,
}

impl GoogleState {
    /// Iterates panel rows for all tracked Google accounts with any matched passive quota bars.
    pub fn rows(&self) -> impl Iterator<Item = Row> + '_ {
        self.store
            .accounts
            .iter()
            .map(|account| row_for(account, reading_for(&self.usage, account)))
    }

    /// Returns the active isolated profile for `config.set`, or `None` for default `~/.gemini`.
    pub fn active_profile(&self) -> Option<AntigravityProfileConfig> {
        let active = self.store.accounts.iter().find(|account| account.active)?;
        if active.is_system() {
            return None;
        }
        let dir = self.paths.as_ref()?.profiles.join(&active.id);
        Some(AntigravityProfileConfig {
            id: active.id.clone(),
            dir: dir.to_string_lossy().into_owned(),
            auth_method: active.auth_method,
            gcp_project: None,
            gcp_location: None,
        })
    }

    /// Applies a freshly loaded or watched passive quota cache; seeds system account if needed.
    pub fn apply_usage(&mut self, cache: GoogleUsageCache) -> bool {
        let mut changed = self.usage != cache;
        self.usage = cache;
        if self.store.accounts.is_empty()
            && let Some(first) = self.usage.accounts.values().next()
        {
            self.store.accounts.push(GoogleAccount {
                email: first.email.clone(),
                plan: first.plan_tier.clone(),
                ..system_account(true)
            });
            changed = true;
        }
        for account in &mut self.store.accounts {
            let Some(reading) = reading_for(&self.usage, account) else {
                continue;
            };
            if account.email.is_none() && reading.email.is_some() {
                account.email.clone_from(&reading.email);
                changed = true;
            }
            if account.plan.is_none() && reading.plan_tier.is_some() {
                account.plan.clone_from(&reading.plan_tier);
                changed = true;
            }
        }
        changed
    }

    /// Records native ACP `AccountLimits` (`provider == "antigravity"`, future `#1968`).
    /// Skips redundant updates when values haven't changed within [`SAME_READING_FRESH_S`].
    pub fn record_live_limits(&mut self, limits: &AccountLimits, now_s: f64) -> bool {
        let windows = windows_from_live(limits);
        if windows.is_empty() {
            return false;
        }
        let account = self.ensure_active_mut();
        let key = account_usage_key(account);
        let reading = GoogleUsageReading {
            email: account.email.clone(),
            plan_tier: account.plan.clone(),
            measured_at: now_s,
            windows,
        };
        if let Some(prev) = self.usage.accounts.get(&key)
            && prev.same_values(&reading)
            && (now_s - prev.measured_at) < SAME_READING_FRESH_S
        {
            return false;
        }
        self.usage.accounts.insert(key, reading);
        true
    }

    /// Updates the active Google account's email/plan from `providers.status`, seeding the default
    /// system profile when Antigravity is ready even before email or quota arrives.
    pub fn note_status(&mut self, email: Option<String>, plan: Option<String>) -> bool {
        let was_empty = self.store.accounts.is_empty();
        let account = self.ensure_active_mut();
        let mut changed = was_empty;
        if let Some(email) = email
            && account.email.as_deref() != Some(email.as_str())
        {
            account.email = Some(email);
            changed = true;
        }
        if let Some(plan) = plan
            && account.plan.as_deref() != Some(plan.as_str())
        {
            account.plan = Some(plan);
            changed = true;
        }
        changed
    }

    /// Manually activates the Google profile with `id`. Never called by Claude's auto-switch.
    pub fn switch(&mut self, id: &str) -> bool {
        if !self.store.accounts.iter().any(|account| account.id == id) {
            return false;
        }
        let mut changed = false;
        for account in &mut self.store.accounts {
            let next = account.id == id;
            if account.active != next {
                account.active = next;
                changed = true;
            }
        }
        changed
    }

    /// Creates a new isolated manual Google profile, activates it, and returns `(account, dir)`.
    pub fn add_isolated(&mut self, now_ms: u128) -> Option<(GoogleAccount, PathBuf)> {
        let profiles_root = self.paths.as_ref()?.profiles.clone();
        if self.store.accounts.is_empty() {
            self.store.accounts.push(system_account(false));
        }
        for account in &mut self.store.accounts {
            account.active = false;
        }
        self.next_id = self.next_id.saturating_add(1);
        let id = format!("g-{now_ms}-{}", self.next_id);
        let index = self
            .store
            .accounts
            .iter()
            .filter(|account| !account.is_system())
            .count()
            + 1;
        let account = GoogleAccount {
            id: id.clone(),
            label: format!("Google Account {index}"),
            email: None,
            auth_method: Some(AntigravityAuthMethod::OauthPersonal),
            plan: None,
            active: true,
        };
        let dir = profiles_root.join(&id);
        self.store.accounts.push(account.clone());
        Some((account, dir))
    }

    /// Removes the profile `id` from Koyo's non-secret list, activating another if it was active.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.store.accounts.len();
        self.store.accounts.retain(|account| account.id != id);
        if self.store.accounts.len() == before {
            return false;
        }
        if !self.store.accounts.is_empty() && !self.store.accounts.iter().any(|a| a.active) {
            self.store.accounts[0].active = true;
        }
        true
    }

    fn ensure_active_mut(&mut self) -> &mut GoogleAccount {
        if self.store.accounts.is_empty() {
            self.store.accounts.push(system_account(true));
        }
        let index = self
            .store
            .accounts
            .iter()
            .position(|account| account.active)
            .unwrap_or(0);
        self.store.accounts[index].active = true;
        &mut self.store.accounts[index]
    }
}

/// Shell command to sign in to an isolated Antigravity profile in a Koyo terminal tab.
pub fn login_command(profile_dir: &Path) -> String {
    format!(
        "agy acp --login --gemini-dir {} --app-data-dir antigravity-acp",
        shell_quote(profile_dir)
    )
}

/// Loads `google-accounts.json`, `google-usage.json`, and `statusLine` toggle state off-thread.
pub fn load(paths: &GooglePaths, may: Blocking<'_>) -> GoogleLoaded {
    let store: GoogleStore = kept_file::read(&paths.accounts, may).unwrap_or_default();
    let usage: GoogleUsageCache = kept_file::read(&paths.usage, may).unwrap_or_default();
    #[cfg(target_os = "macos")]
    let usage_modified = kept_file::watch::modified(&paths.usage, may);
    #[cfg(not(target_os = "macos"))]
    let usage_modified = None;
    let statusline_enabled = paths
        .agy_settings
        .as_deref()
        .is_some_and(|path| is_statusline_enabled(path, may));
    GoogleLoaded {
        store,
        usage,
        statusline_enabled,
        usage_modified,
    }
}

fn system_account(active: bool) -> GoogleAccount {
    GoogleAccount {
        id: SYSTEM_PROFILE_ID.to_owned(),
        label: SYSTEM_LABEL.to_owned(),
        email: None,
        auth_method: Some(AntigravityAuthMethod::OauthPersonal),
        plan: None,
        active,
    }
}

fn account_usage_key(account: &GoogleAccount) -> String {
    if let Some(email) = account.email.as_deref() {
        cache_key(Some(email))
    } else if account.is_system() {
        DEFAULT_EMAIL_KEY.to_owned()
    } else {
        account.id.clone()
    }
}

fn reading_for<'a>(
    usage: &'a GoogleUsageCache,
    account: &GoogleAccount,
) -> Option<&'a GoogleUsageReading> {
    account
        .email
        .as_deref()
        .map(|email| cache_key(Some(email)))
        .and_then(|key| usage.accounts.get(&key))
        .or_else(|| usage.accounts.get(&account.id))
        .or_else(|| {
            account
                .is_system()
                .then(|| usage.accounts.get(DEFAULT_EMAIL_KEY))
                .flatten()
        })
}

fn row_for(account: &GoogleAccount, reading: Option<&GoogleUsageReading>) -> Row {
    let bars = reading
        .map(|reading| {
            reading
                .windows
                .iter()
                .map(|window| Bar {
                    label: window.label.clone().into(),
                    percent: Some(window.used_percent),
                    resets_at: window.resets_at,
                    pace: None,
                    period_s: window.period_s,
                })
                .collect()
        })
        .unwrap_or_default();
    Row {
        number: account.id.clone(),
        provider: Provider::Google,
        email: account.display_name().to_owned().into(),
        organisation: None,
        plan: account
            .plan
            .clone()
            .or_else(|| reading.and_then(|r| r.plan_tier.clone()))
            .map(Into::into),
        active: account.active,
        disabled: false,
        switchable: true,
        bars,
        measured_at: reading.map(|reading| reading.measured_at),
        problem: None,
    }
}

fn windows_from_live(limits: &AccountLimits) -> Vec<GoogleQuotaWindow> {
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
        resets_at: poll_policy::parse_reset_ts(Some(&window.resets_at.0)),
        period_s,
    }
}
