//! Manual Google Antigravity account profiles (`<data_dir>/google-accounts.json`) and passive
//! quota cache data model (`google_statusline.rs` adapts `agy`'s `statusLine` CLI into this).
//!
//! Stores only non-secret profile metadata (id, label, email, auth method, plan, active flag).
//! Never reads Google OAuth tokens, never polls private Google endpoints, and never participates
//! in Claude's `Auto-switch` engine.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui_kit::Task;
use koyo_accounts::pace::WEEKLY_PERIOD_S;
use koyo_agent::protocol::limits::AccountLimits;
use koyo_agent::protocol::methods::{AntigravityAuthMethod, AntigravityProfileConfig};
use serde::{Deserialize, Serialize};

use super::google_cli::{row_for, windows_from_live};
use super::google_statusline::{STATUSLINE_CHAIN_FILE, agy_settings_path, shell_quote};
use super::model::Row;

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

/// In-memory state for manual Google accounts and their quota readings.
#[derive(Default)]
pub struct GoogleState {
    pub paths: Option<GooglePaths>,
    pub loaded: bool,
    pub executable: Option<PathBuf>,
    pub refreshing: bool,
    pub last_attempt_at: Option<f64>,
    pub store: GoogleStore,
    pub usage: GoogleUsageCache,
    pub statusline_enabled: bool,
    /// Last Google-specific message shown in Settings → Accounts (separate from Claude's `said`).
    pub said: Option<String>,
    next_id: u64,
    pub(super) watching: Option<Task<()>>,
}

impl GoogleState {
    /// Builds panel rows for all tracked Google accounts with any matched quota bars.
    pub fn rows(&self) -> Vec<Row> {
        let claimed = self.claimed_keys();
        self.store
            .accounts
            .iter()
            .map(|account| row_for(account, reading_for(&self.usage, account, &claimed)))
            .collect()
    }

    /// Timestamp when the active Google account's quota was last measured, if any.
    pub fn active_measured_at(&self) -> Option<f64> {
        let active = self.store.accounts.iter().find(|account| account.active)?;
        let claimed = self.claimed_keys();
        reading_for(&self.usage, active, &claimed).map(|reading| reading.measured_at)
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
        let claimed = self.claimed_keys();
        for account in &mut self.store.accounts {
            let Some(reading) = reading_for(&self.usage, account, &claimed) else {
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
    pub fn record_live_limits(&mut self, limits: &AccountLimits, now_s: f64) -> bool {
        self.record_windows(windows_from_live(limits), now_s)
    }

    /// Records quota windows for the active Google account (from `agy --print /usage` or ACP),
    /// preserving any existing email/plan metadata on its cache entry.
    pub fn record_windows(&mut self, windows: Vec<GoogleQuotaWindow>, now_s: f64) -> bool {
        if windows.is_empty() {
            return false;
        }
        let claimed = self.claimed_keys();
        let active_idx = self.ensure_active_index();
        let existing_key = reading_key_for(&self.usage, &self.store.accounts[active_idx], &claimed)
            .map(str::to_owned);
        let account = &mut self.store.accounts[active_idx];
        let key = existing_key.unwrap_or_else(|| account_usage_key(account));
        let prev = self.usage.accounts.get(&key);
        let email = account
            .email
            .clone()
            .or_else(|| prev.and_then(|entry| entry.email.clone()));
        let plan_tier = account
            .plan
            .clone()
            .or_else(|| prev.and_then(|entry| entry.plan_tier.clone()));
        if account.email.is_none() && email.is_some() {
            account.email.clone_from(&email);
        }
        if account.plan.is_none() && plan_tier.is_some() {
            account.plan.clone_from(&plan_tier);
        }
        let reading = GoogleUsageReading {
            email,
            plan_tier,
            measured_at: now_s,
            windows,
        };
        if let Some(prev) = prev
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

    fn ensure_active_index(&mut self) -> usize {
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
        index
    }

    fn ensure_active_mut(&mut self) -> &mut GoogleAccount {
        let index = self.ensure_active_index();
        &mut self.store.accounts[index]
    }

    fn claimed_keys(&self) -> Vec<String> {
        self.store
            .accounts
            .iter()
            .filter_map(|account| account.email.as_deref().map(|email| cache_key(Some(email))))
            .collect()
    }
}

/// Shell command to sign in to an isolated Antigravity profile in a Koyo terminal tab.
pub fn login_command(profile_dir: &Path) -> String {
    format!(
        "agy acp --login --gemini-dir {} --app-data-dir antigravity-acp",
        shell_quote(profile_dir)
    )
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

fn reading_key_for<'a>(
    usage: &'a GoogleUsageCache,
    account: &GoogleAccount,
    claimed: &[String],
) -> Option<&'a str> {
    if let Some(email) = account.email.as_deref() {
        let key = cache_key(Some(email));
        if let Some((found, _)) = usage.accounts.get_key_value(&key) {
            return Some(found.as_str());
        }
    }
    if let Some((found, _)) = usage.accounts.get_key_value(&account.id) {
        return Some(found.as_str());
    }
    if account.is_system() {
        if let Some((found, _)) = usage.accounts.get_key_value(DEFAULT_EMAIL_KEY) {
            return Some(found.as_str());
        }
        return usage
            .accounts
            .iter()
            .filter(|(key, _)| !claimed.iter().any(|taken| taken == *key))
            .max_by(|(_, left), (_, right)| left.measured_at.total_cmp(&right.measured_at))
            .map(|(key, _)| key.as_str());
    }
    None
}

fn reading_for<'a>(
    usage: &'a GoogleUsageCache,
    account: &GoogleAccount,
    claimed: &[String],
) -> Option<&'a GoogleUsageReading> {
    reading_key_for(usage, account, claimed).and_then(|key| usage.accounts.get(key))
}
