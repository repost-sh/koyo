//! [`Accounts`] operations for manual Google Antigravity profiles and lazy `google-usage.json`
//! watching through [`kept_file::watch`].

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::Context;
use koyo_agent::protocol::limits::AccountLimits;
use koyo_agent::protocol::methods::{AntigravityProfileConfig, ProviderState, ProviderStatus};
use serde::Serialize;

use super::google::{GoogleAccount, GooglePaths, GoogleQuotaWindow, GoogleStore, GoogleUsageCache};
use super::google_cli::{
    self, GOOGLE_REFRESH_TTL_S, GOOGLE_RETRY_BACKOFF_S,
};
use super::google_statusline::{
    is_statusline_current, is_statusline_enabled, set_statusline_enabled,
};
use super::model::Provider;
use super::{Accounts, AntigravityProfileChanged, now};
use crate::blocking::{self, Blocking};
use crate::kept_file;
use crate::settings;

#[derive(Clone, Debug, Default)]
struct GoogleLoaded {
    store: GoogleStore,
    usage: GoogleUsageCache,
    statusline_enabled: bool,
    usage_modified: Option<SystemTime>,
}

fn load_google(paths: &GooglePaths, may: Blocking<'_>) -> GoogleLoaded {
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

impl Accounts {
    /// Loads Google profiles + passive usage off-thread; auto-enables `statusLine` when desired.
    pub(crate) fn start_google(&mut self, paths: GooglePaths, cx: &mut Context<Self>) {
        self.google.paths = Some(paths.clone());
        let want_statusline = settings::get(cx).accounts.track_google_quota;
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let loaded = blocking::spawn(&bg, move |may| {
                let mut loaded = load_google(&paths, may);
                if want_statusline
                    && let Some(settings_path) = paths.agy_settings.as_deref()
                    && agy_installed_dir(settings_path, may)
                    && let Ok(exe) = std::env::current_exe()
                    && !is_statusline_current(settings_path, &exe, may)
                    && set_statusline_enabled(true, Some(&exe), settings_path, &paths.chain, may)
                        .is_ok()
                {
                    loaded.statusline_enabled = true;
                }
                loaded
            })
            .await;
            let _ = this.update(cx, |accounts, cx| {
                let prev_profile = accounts.google.active_profile();
                let has_data = !loaded.store.accounts.is_empty()
                    || !loaded.usage.accounts.is_empty()
                    || loaded.statusline_enabled;
                accounts.google.loaded = true;
                if accounts.google.store.accounts.is_empty() {
                    accounts.google.store = loaded.store;
                }
                accounts.google.statusline_enabled = loaded.statusline_enabled;
                let prev_accounts = accounts.google.store.accounts.clone();
                accounts.google.apply_usage(loaded.usage);
                if accounts.google.store.accounts != prev_accounts {
                    save_kept(
                        accounts.google.paths.as_ref().map(|p| p.accounts.clone()),
                        &accounts.google.store,
                        cx,
                    );
                }
                if accounts.google.statusline_enabled || !accounts.google.usage.accounts.is_empty()
                {
                    accounts.ensure_google_watch(loaded.usage_modified, cx);
                }
                if has_data {
                    accounts.sync_google_rows();
                    if accounts.google.active_profile() != prev_profile {
                        cx.emit(AntigravityProfileChanged);
                    }
                    cx.notify();
                }
                accounts.refresh_google_if_due(GOOGLE_REFRESH_TTL_S, cx);
            });
        })
        .detach();
    }

    /// Syncs `agy`'s passive `statusLine` hook with `settings.accounts.track_google_quota`.
    pub(super) fn follow_google_quota(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.google.loaded && self.google.statusline_enabled != enabled {
            self.set_statusline_enabled(enabled, cx);
        }
        if enabled {
            self.refresh_google_if_due(GOOGLE_REFRESH_TTL_S, cx);
        }
    }

    /// Manually activates Google profile `id` and persists the selection.
    pub(crate) fn switch_google(&mut self, id: &str, cx: &mut Context<Self>) {
        let prev = self.google.active_profile();
        if self.google.switch(id) {
            self.commit_google_store(prev.as_ref(), cx);
        }
    }

    /// Creates a new isolated manual Google profile, activates it, and returns its directory.
    pub(crate) fn add_google_account(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(GoogleAccount, PathBuf)> {
        let prev = self.google.active_profile();
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let added = self.google.add_isolated(now_ms)?;
        self.google.said = None;
        self.commit_google_store(prev.as_ref(), cx);
        Some(added)
    }

    /// Removes Google profile `id` from Koyo's manual list and persists.
    pub(crate) fn remove_google(&mut self, id: &str, cx: &mut Context<Self>) {
        let prev = self.google.active_profile();
        if self.google.remove(id) {
            self.commit_google_store(prev.as_ref(), cx);
        }
    }

    /// Records a Google-specific hint or message (e.g. manual login command fallback).
    pub(crate) fn say_google(&mut self, message: Option<String>, cx: &mut Context<Self>) {
        if self.google.said != message {
            self.google.said = message;
            cx.notify();
        }
    }

    /// Enables or disables `agy`'s passive `statusLine` hook off the main thread.
    pub(crate) fn set_statusline_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let Some(paths) = self.google.paths.as_ref() else {
            return;
        };
        let Some(settings_path) = paths.agy_settings.clone() else {
            return;
        };
        let chain_path = paths.chain.clone();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let outcome = blocking::spawn(&bg, move |may| {
                let exe = if enabled {
                    Some(std::env::current_exe().map_err(|err| err.to_string())?)
                } else {
                    None
                };
                set_statusline_enabled(enabled, exe.as_deref(), &settings_path, &chain_path, may)
            })
            .await;
            let _ = this.update(cx, |accounts, cx| {
                match outcome {
                    Ok(()) => {
                        accounts.google.statusline_enabled = enabled;
                        accounts.google.said = None;
                        if enabled {
                            accounts.ensure_google_watch(None, cx);
                        }
                    }
                    Err(error) => {
                        accounts.google.said =
                            Some(format!("Couldn't update Antigravity statusLine: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn apply_google_usage(&mut self, cache: GoogleUsageCache, cx: &mut Context<Self>) {
        let prev_accounts = self.google.store.accounts.clone();
        if self.google.apply_usage(cache) {
            self.sync_google_rows();
            if self.google.store.accounts != prev_accounts {
                save_kept(
                    self.google.paths.as_ref().map(|p| p.accounts.clone()),
                    &self.google.store,
                    cx,
                );
            }
            cx.notify();
        }
    }

    pub(super) fn heard_google_limits(&mut self, limits: &AccountLimits, cx: &mut Context<Self>) {
        if self.google.record_live_limits(limits, now()) {
            self.sync_google_rows();
            save_kept(
                self.google.paths.as_ref().map(|p| p.usage.clone()),
                &self.google.usage,
                cx,
            );
            cx.notify();
        }
    }

    pub(super) fn record_google_cli_usage(
        &mut self,
        windows: Vec<GoogleQuotaWindow>,
        cx: &mut Context<Self>,
    ) {
        let prev_accounts = self.google.store.accounts.clone();
        if self.google.record_windows(windows, now()) {
            self.sync_google_rows();
            save_kept(
                self.google.paths.as_ref().map(|p| p.usage.clone()),
                &self.google.usage,
                cx,
            );
            if self.google.store.accounts != prev_accounts {
                save_kept(
                    self.google.paths.as_ref().map(|p| p.accounts.clone()),
                    &self.google.store,
                    cx,
                );
            }
            cx.notify();
        }
    }

    /// Runs `agy --print /usage --output-format json` off-thread when quota tracking is on and
    /// the active Google account's reading is missing or older than `max_age_s`.
    pub(super) fn refresh_google_if_due(&mut self, max_age_s: f64, cx: &mut Context<Self>) {
        if cfg!(test)
            || cfg!(feature = "visual-check")
            || !settings::get(cx).accounts.track_google_quota
            || self.google.refreshing
        {
            return;
        }
        let Some(executable) = self.google.executable.clone() else {
            return;
        };
        let now_s = now();
        let backoff = GOOGLE_RETRY_BACKOFF_S.min(max_age_s);
        if self
            .google
            .last_attempt_at
            .is_some_and(|at| now_s - at < backoff)
        {
            return;
        }
        if self
            .google
            .active_measured_at()
            .is_some_and(|at| now_s - at < max_age_s)
        {
            return;
        }
        self.google.refreshing = true;
        self.google.last_attempt_at = Some(now_s);
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let windows = blocking::spawn(&bg, move |may| google_cli::fetch_usage(&executable, may))
                .await;
            let _ = this.update(cx, |accounts, cx| {
                accounts.google.refreshing = false;
                if let Some(windows) = windows {
                    accounts.record_google_cli_usage(windows, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn providers_status_google(
        &mut self,
        statuses: &[ProviderStatus],
        cx: &mut Context<Self>,
    ) {
        let Some(status) = statuses
            .iter()
            .find(|status| status.provider == "antigravity")
        else {
            return;
        };
        if status.state == ProviderState::Missing {
            return;
        }
        if let Some(executable) = status.executable.as_deref() {
            self.google.executable = Some(PathBuf::from(executable));
        }
        if self.google.loaded
            && settings::get(cx).accounts.track_google_quota
            && !self.google.statusline_enabled
        {
            self.set_statusline_enabled(true, cx);
        }
        if status.state != ProviderState::Ready && status.account.is_none() {
            return;
        }
        let email = status.account.as_ref().and_then(|a| a.email.clone());
        let plan = status.account.as_ref().and_then(|a| a.plan.clone());
        let prev = self.google.active_profile();
        if self.google.note_status(email, plan) {
            self.commit_google_store(prev.as_ref(), cx);
        }
        self.refresh_google_if_due(GOOGLE_REFRESH_TTL_S, cx);
    }

    fn commit_google_store(
        &mut self,
        prev_profile: Option<&AntigravityProfileConfig>,
        cx: &mut Context<Self>,
    ) {
        self.sync_google_rows();
        save_kept(
            self.google.paths.as_ref().map(|p| p.accounts.clone()),
            &self.google.store,
            cx,
        );
        if self.google.active_profile().as_ref() != prev_profile {
            cx.emit(AntigravityProfileChanged);
        }
        cx.notify();
    }

    fn sync_google_rows(&mut self) {
        self.view.rows.retain(|row| row.provider != Provider::Google);
        self.view.rows.extend(self.google.rows());
    }

    /// Follows `google-usage.json` as the status line writes it. Not in a test: the thread that
    /// watches is a real one, and what it hears would wake the test from outside its scheduler.
    #[cfg(target_os = "macos")]
    fn ensure_google_watch(&mut self, seen: Option<SystemTime>, cx: &mut Context<Self>) {
        if cfg!(test) || self.google.watching.is_some() {
            return;
        }
        let Some(path) = self.google.paths.as_ref().map(|paths| paths.usage.clone()) else {
            return;
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let started = blocking::thread("google usage watch", move |may| {
            let initial = seen.or_else(|| kept_file::watch::modified(&path, may));
            kept_file::watch::watch(&path, initial, may, |_, may| {
                let cache: GoogleUsageCache = kept_file::read(&path, may).unwrap_or_default();
                tx.unbounded_send(cache).is_ok()
            });
        });
        if let Err(error) = started {
            log::warn!("couldn't watch google-usage.json: {error}");
            return;
        }
        self.google.watching = Some(cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(cache) = rx.next().await {
                if this
                    .update(cx, |accounts, cx| accounts.apply_google_usage(cache, cx))
                    .is_err()
                {
                    return;
                }
            }
        }));
    }

    #[cfg(not(target_os = "macos"))]
    fn ensure_google_watch(&mut self, _: Option<SystemTime>, _: &mut Context<Self>) {}
}

fn agy_installed_dir(settings_path: &std::path::Path, _: Blocking<'_>) -> bool {
    settings_path.exists()
        || settings_path
            .parent()
            .and_then(std::path::Path::parent)
            .is_some_and(std::path::Path::is_dir)
}

fn save_kept<T: Serialize>(path: Option<PathBuf>, value: &T, cx: &mut Context<Accounts>) {
    kept_file::write_due(path.zip(kept_file::encode(value)), cx);
}
