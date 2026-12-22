//! `accounts_list`, and each account as it and the person's own list on a device say it
//! (`control/accounts.rs`): the accounts as the sidebar's panel shows them (`accounts/`), Claude's then
//! Google Antigravity's, each window as of now: a Claude window past its reset is empty, with no
//! reset till a reply says one, and a Google one has started again, its reset a period on.

use gpui_kit::App;
use koyo_app_api::ops::accounts::{Account, AccountProvider, AccountWindow, AccountsListOutput};

use crate::accounts::Row;
use crate::control::accounts::pickable;

/// Seconds since the epoch as the operation's milliseconds; before it, 0.
fn ms(at: f64) -> u64 {
    (at * 1000.) as u64
}

/// The accounts the person picks among on a device, without what a pick names each by.
pub(crate) fn list(cx: &App) -> AccountsListOutput {
    let accounts = pickable(cx).accounts;
    AccountsListOutput {
        accounts: accounts.into_iter().map(|pickable| pickable.account).collect(),
    }
}

/// `row` as every client reads it, its windows as of `now`.
pub(crate) fn account(provider: AccountProvider, row: &Row, now: f64) -> Account {
    let windows = (row.bars.iter())
        .map(|bar| {
            let bar = bar.as_of(now);
            AccountWindow {
                name: bar.label.to_string(),
                percent: bar.percent,
                resets_at: bar.resets_at.map(ms),
            }
        })
        .collect();
    Account {
        provider,
        name: row.email.to_string(),
        in_use: row.in_use,
        plan: row.plan.as_ref().map(ToString::to_string),
        token_expires_at: row.expires_at.map(ms),
        windows,
        read_at: row.measured_at.map(ms),
    }
}
