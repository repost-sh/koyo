//! Pairing a server with this Mac's Claude accounts (`koyo_accounts::pool::server_login`): a
//! field dialog through them in turn (`field_dialog::ask`), each asking for the token `claude
//! setup-token` prints signed in as that account, shown as dots. Pair keeps it in the pool, where
//! the server's gateway takes it, and goes on. Add Server's sheet goes on to it once the server is
//! ready, through every account the server isn't paired with, each with Skip; a server's row opens
//! to its Claude accounts, each paired until a day with Unpair, or with Pair, which asks for that
//! one with Cancel.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::{App, ElementId, ParentElement as _, SharedString, Styled as _, Window, div};
use koyo_accounts::pool::{AccountKey, HostToken};
use koyo_gateway_control::{DeviceId, Member};

use super::super::components::{PillButton, SettingRow};
use super::super::details::DetailRow;
use super::super::field_dialog::{self, Field, Leave};
use crate::accounts::{self, now};
use crate::theme;

#[cfg(test)]
mod tests;

/// What each account's field says under its heading.
const NOTE: &str = "Run claude setup-token as this account and paste the token.";

/// The accounts this Mac keeps that the server `server` isn't paired with.
pub(super) fn unpaired(server: DeviceId, cx: &App) -> Vec<AccountKey> {
    let accounts = accounts::accounts(cx);
    let accounts = accounts.read(cx);
    let paired = accounts.paired(server);
    (accounts.kept_logins())
        .filter(|account| paired.is_none_or(|paired| !paired.contains_key(*account)))
        .cloned()
        .collect()
}

/// Asks over `window` for the token pairing the server `server`, called `name`, with each of
/// `asked` in turn, each left as `leave` says.
pub(super) fn open(
    (server, name): (DeviceId, &str),
    asked: Vec<AccountKey>,
    leave: Leave,
    window: &mut Window,
    cx: &mut App,
) {
    field_dialog::ask(fields(server, name, asked), leave, window, cx);
}

/// The fields asking for the token pairing the server `server`, called `name`, with each of
/// `asked`.
fn fields(server: DeviceId, name: &str, asked: Vec<AccountKey>) -> Vec<Field> {
    (asked.into_iter())
        .map(|account| Field {
            ids: ["remote-access-pairing-leave", "remote-access-pairing-pair"],
            title: format!("Pair {} with {name}", account.email).into(),
            note: NOTE.into(),
            placeholder: Some("Token"),
            value: String::new(),
            secret: true,
            keeps: "Pair",
            save: Box::new(move |typed, cx| {
                let token = HostToken::new(typed, now())
                    .map_err(|why| SharedString::from(why.to_string()))?;
                accounts::accounts(cx).read(cx).pair(server, &account, Some(&token));
                Ok(())
            }),
        })
        .collect()
}

/// A Linux server's row, `row`, for the server `member`, opened: its Claude accounts, each this
/// Mac keeps and each it's paired with.
pub(super) fn accounts_of(row: SettingRow, member: &Member, cx: &App) -> SettingRow {
    let accounts = accounts::accounts(cx);
    let accounts = accounts.read(cx);
    let server = member.device;
    let paired = accounts.paired(server);
    let mut listed: BTreeSet<&AccountKey> = accounts.kept_logins().collect();
    listed.extend(paired.into_iter().flat_map(BTreeMap::keys));
    if listed.is_empty() {
        return row;
    }
    let muted = theme::palette(cx).muted;
    let details = listed.into_iter().map(|account| {
        let id = |what: &str| {
            ElementId::Name(format!("remote-access-{what}-{server}-{}", account.name()).into())
        };
        let line = DetailRow::new(account.email.clone());
        let token = paired.and_then(|paired| paired.get(account));
        let account = account.clone();
        if let Some(token) = token {
            let until = format!("Until {}", day(token.expires_at()));
            return line
                .beside(div().text_sm().text_color(muted).child(until))
                .beside(PillButton::new(id("unpair"), "Unpair").on_click(move |_, _, cx| {
                    accounts::accounts(cx).read(cx).pair(server, &account, None);
                }));
        }
        let name = member.name.clone();
        line.beside(PillButton::new(id("pair"), "Pair").on_click(move |_, window, cx| {
            let asked = vec![account.clone()];
            open((server, &name), asked, Leave::Cancel, window, cx);
        }))
    });
    row.details(format!("remote-access-accounts-{server}"), details.collect::<Vec<_>>())
}

/// Whether the server `member` is paired with no Claude account, so runs none.
pub(super) fn runs_none(member: &Member, cx: &App) -> bool {
    accounts::accounts(cx).read(cx).paired(member.device).is_none()
}

/// The day of `at`, seconds since the epoch, here: "7 Dec 2027".
fn day(at: f64) -> String {
    chrono::DateTime::from_timestamp(at as i64, 0).map_or_else(String::new, |at| {
        at.with_timezone(&chrono::Local).format("%-d %b %Y").to_string()
    })
}
