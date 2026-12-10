//! `claude_accounts_list`: the accounts as the sidebar's panel shows them (`accounts/`), each
//! window as of now: a Claude window past its reset is empty, with no reset till a reply says
//! one, and a Google one has started again, its reset a period on.

use gpui_kit::App;
use koyo_app_control::ControlError;
use koyo_app_control::ops::accounts::{
    AccountWindow, ClaudeAccount, ClaudeAccountsListOutput, GoogleAccountInfo,
    GoogleAccountsListOutput,
};
use serde_json::Value;

use super::output;
use crate::accounts::{self, Provider, Row};
use crate::settings;

/// Seconds since the epoch as the operation's milliseconds; before it, 0.
fn ms(at: f64) -> u64 {
    (at * 1000.) as u64
}

pub(crate) fn list(cx: &App) -> Result<Value, ControlError> {
    let now = accounts::now();
    let view = accounts::view(cx);
    output(&ClaudeAccountsListOutput {
        accounts: view
            .rows_for(Provider::Anthropic)
            .map(|row| account(row, now))
            .collect(),
    })
}

pub(crate) fn list_google(cx: &App) -> Result<Value, ControlError> {
    let now = accounts::now();
    let view = accounts::view(cx);
    let saved = accounts::google_accounts(cx);
    let tracking_enabled = settings::get(cx).accounts.track_google_quota;
    let accounts: Vec<GoogleAccountInfo> = view
        .rows_for(Provider::Google)
        .map(|row| {
            let email = saved
                .iter()
                .find(|entry| entry.id == row.number)
                .and_then(|entry| entry.email.clone());
            GoogleAccountInfo {
                id: row.number.clone(),
                label: row.email.to_string(),
                email,
                plan: row.plan.as_ref().map(ToString::to_string),
                active: row.in_use,
                windows: windows(row, now),
                read_at: row.measured_at.map(ms),
            }
        })
        .collect();
    let any_windows = accounts.iter().any(|entry| !entry.windows.is_empty());
    let note = (!any_windows).then(|| {
        if tracking_enabled {
            "No Google Antigravity quota reading has been recorded yet; Koyo refreshes it \
             automatically through `agy --print /usage` once Antigravity is ready."
                .to_owned()
        } else {
            "Google quota tracking is turned off in Settings → Accounts.".to_owned()
        }
    });
    output(&GoogleAccountsListOutput {
        tracking_enabled,
        accounts,
        note,
    })
}

fn windows(row: &Row, now: f64) -> Vec<AccountWindow> {
    (row.bars.iter())
        .map(|bar| {
            let bar = bar.as_of(now);
            AccountWindow {
                name: bar.label.to_string(),
                percent: bar.percent,
                resets_at: bar.resets_at.map(ms),
                ahead_of_pace: bar.ahead_of_pace(),
            }
        })
        .collect()
}

/// `row` as agents read it, its windows as of `now`.
fn account(row: &Row, now: f64) -> ClaudeAccount {
    ClaudeAccount {
        email: row.email.to_string(),
        in_use: row.in_use,
        token_expires_at: row.expires_at.map(ms),
        windows: windows(row, now),
        read_at: row.measured_at.map(ms),
    }
}
