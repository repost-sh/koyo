//! Grok (`SpaceXSI`) account state and cached usage (`<data_dir>/grok-usage.json`), wired into
//! [`Accounts`] beside Claude and Google Antigravity.

use std::path::{Path, PathBuf};

use gpui_kit::Context;
use koyo_agent::methods::{ProviderState, ProviderStatus};

use super::grok_cli::{self, GrokUsageReading};
use super::model::{Provider, Row};
use super::quota::{QuotaRefreshGate, QuotaWindow, REFRESH_TTL_S, SAME_READING_FRESH_S};
use super::Accounts;
use crate::blocking;
use crate::kept_file;

const GROK_USAGE_FILE: &str = "grok-usage.json";
const GROK_ACCOUNT_ID: &str = "default";

/// In-memory state for the active Grok account and its last usage reading.
#[derive(Default)]
pub(super) struct GrokState {
    usage_path: Option<PathBuf>,
    executable: Option<PathBuf>,
    email: Option<String>,
    plan: Option<String>,
    ready: bool,
    gate: QuotaRefreshGate,
    reading: Option<GrokUsageReading>,
}

impl GrokState {
    /// Builds the Grok account row when signed in or when a cached reading exists.
    fn row(&self) -> Option<Row> {
        if !self.ready && self.reading.is_none() {
            return None;
        }
        let email = self
            .email
            .as_deref()
            .or_else(|| self.reading.as_ref().and_then(|r| r.email.as_deref()))
            .unwrap_or_else(|| Provider::Grok.label());
        let plan = self
            .plan
            .as_deref()
            .or_else(|| self.reading.as_ref().and_then(|r| r.plan.as_deref()))
            .map(Into::into);
        let bars = self
            .reading
            .as_ref()
            .map(|reading| reading.windows.iter().map(QuotaWindow::to_bar).collect())
            .unwrap_or_default();
        Some(Row {
            number: GROK_ACCOUNT_ID.to_owned(),
            provider: Provider::Grok,
            email: email.to_owned().into(),
            plan,
            in_use: true,
            bars,
            measured_at: self.measured_at(),
            key: None,
            expires_at: None,
        })
    }

    fn measured_at(&self) -> Option<f64> {
        self.reading.as_ref().map(|reading| reading.measured_at)
    }

    fn apply_reading(&mut self, incoming: GrokUsageReading) -> bool {
        if self.email.is_none() && incoming.email.is_some() {
            self.email.clone_from(&incoming.email);
        }
        if self.plan.is_none() && incoming.plan.is_some() {
            self.plan.clone_from(&incoming.plan);
        }
        if let Some(prev) = self.reading.as_ref()
            && prev.same_values(&incoming)
            && (incoming.measured_at - prev.measured_at) < SAME_READING_FRESH_S
        {
            return false;
        }
        self.reading = Some(incoming);
        true
    }
}

impl Accounts {
    /// Loads cached Grok usage off-thread and schedules an initial refresh if due.
    pub(crate) fn start_grok(&mut self, data_dir: &Path, cx: &mut Context<Self>) {
        let path = data_dir.join(GROK_USAGE_FILE);
        self.grok.usage_path = Some(path.clone());
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let cached: Option<GrokUsageReading> =
                blocking::spawn(&bg, move |may| kept_file::read(&path, may)).await;
            let _ = this.update(cx, |accounts, cx| {
                if let Some(reading) = cached
                    && accounts.grok.reading.is_none()
                    && accounts.grok.apply_reading(reading)
                {
                    accounts.sync_grok_rows();
                    cx.notify();
                }
                accounts.refresh_grok_if_due(REFRESH_TTL_S, cx);
            });
        })
        .detach();
    }

    /// Updates Grok account metadata from `ListProviders` and triggers a usage refresh.
    pub(super) fn providers_status_grok(
        &mut self,
        statuses: &[ProviderStatus],
        cx: &mut Context<Self>,
    ) {
        let Some(status) = statuses
            .iter()
            .find(|status| status.provider == crate::providers::GROK)
        else {
            return;
        };
        if let Some(executable) = status.executable.as_deref() {
            self.grok.executable = Some(PathBuf::from(executable));
        }
        let was_ready = self.grok.ready;
        let ready = status.state == ProviderState::Ready || status.account.is_some();
        self.grok.ready = ready;
        let mut changed = was_ready != ready;
        if let Some(email) = status.account.as_ref().and_then(|a| a.email.as_deref())
            && self.grok.email.as_deref() != Some(email)
        {
            self.grok.email = Some(email.to_owned());
            changed = true;
        }
        if let Some(plan) = status.account.as_ref().and_then(|a| a.plan.as_deref())
            && self.grok.plan.as_deref() != Some(plan)
        {
            self.grok.plan = Some(plan.to_owned());
            changed = true;
        }
        if changed {
            self.sync_grok_rows();
            cx.notify();
        }
        if ready {
            self.refresh_grok_if_due(REFRESH_TTL_S, cx);
        }
    }

    /// Refreshes Grok usage off-thread when Grok is ready and missing or older than `max_age_s`.
    pub(super) fn refresh_grok_if_due(&mut self, max_age_s: f64, cx: &mut Context<Self>) {
        if !self.grok.ready {
            return;
        }
        let measured_at = self.grok.measured_at();
        let Some(now_s) = self.grok.gate.try_begin(measured_at, max_age_s) else {
            return;
        };
        let executable = self.grok.executable.clone();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let reading = blocking::spawn(&bg, move |may| {
                grok_cli::fetch_usage(executable.as_deref(), now_s, may)
            })
            .await;
            let _ = this.update(cx, |accounts, cx| {
                accounts.grok.gate.finish();
                if let Some(reading) = reading
                    && accounts.grok.apply_reading(reading)
                {
                    accounts.sync_grok_rows();
                    if let Some(saved) = accounts.grok.reading.as_ref() {
                        kept_file::write_due(
                            accounts
                                .grok
                                .usage_path
                                .clone()
                                .zip(kept_file::encode(saved)),
                            cx,
                        );
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn sync_grok_rows(&mut self) {
        self.view.rows.retain(|row| row.provider != Provider::Grok);
        if let Some(row) = self.grok.row() {
            self.view.rows.push(row);
        }
    }
}
