//! Pairing a server with this Mac's Claude accounts (`koyo_accounts::pool::server_login`): one
//! dialog through them in turn, each asking for the token `claude setup-token` prints signed in
//! as that account, for that server alone, shown as dots. Pair keeps it in the pool, where the
//! server's gateway takes it, and goes on; Skip leaves the account unpaired and goes on; after
//! the last the dialog closes. Add Server's sheet goes on to it once the server is ready, through
//! every account the server isn't paired with; a server's row opens to its accounts, each paired
//! until a day with Unpair, or with Pair, which asks for that one with Cancel.

use std::collections::BTreeSet;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, Focusable as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div,
};
use koyo_accounts::pool::{AccountKey, HostToken};
use koyo_gateway_control::{DeviceId, Member};

use super::super::components::{PillButton, SettingRow};
use super::super::details::DetailRow;
use super::super::field_dialog::{asking, height};
use crate::accounts::{self, now};
use crate::modal::{self, Button, Tone};
use crate::theme;

#[cfg(test)]
mod tests;

const WIDTH: f32 = 420.;

/// What each step says under its heading.
const NOTE: &str = "Run claude setup-token as this account and paste the token.";

/// How the person leaves an account unpaired: Skip, going on to the next, or Cancel, closing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Leave {
    Skip,
    Cancel,
}

/// The server paired, and the accounts it's asked for still.
pub(super) struct Pairing {
    server: DeviceId,
    name: String,
    accounts: Vec<AccountKey>,
    leave: Leave,
    input: Entity<InputState>,
    refused: Option<SharedString>,
    /// The height the dialog was last fitted to.
    fitted: f32,
    _subscription: Subscription,
}

/// The accounts this Mac keeps that the server `server` isn't paired with.
pub(super) fn unpaired(server: DeviceId, cx: &App) -> Vec<AccountKey> {
    let accounts = accounts::accounts(cx);
    let accounts = accounts.read(cx);
    let paired = accounts.paired(&server.to_string());
    (accounts.kept_logins().into_iter())
        .filter(|account| paired.is_none_or(|paired| !paired.contains_key(account)))
        .collect()
}

/// Opens pairing the server `server`, named `name`, with `accounts` in turn over `window`,
/// leaving one unpaired as `leave` says; nothing with none.
pub(super) fn open(
    (server, name): (DeviceId, String),
    accounts: Vec<AccountKey>,
    leave: Leave,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(first) = accounts.first() else {
        return;
    };
    let fitted = height(&title(first, &name), &NOTE.into(), WIDTH, window);
    modal::open(WIDTH, fitted, window, cx, |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("Token"));
        input.focus_handle(cx).focus(window, cx);
        let _subscription = cx.subscribe_in(&input, window, |this: &mut Pairing, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.pair(window, cx);
            }
        });
        Pairing {
            server,
            name,
            accounts,
            leave,
            input,
            refused: None,
            fitted,
            _subscription,
        }
    });
}

/// The heading of the step pairing `account` with the server named `server`.
fn title(account: &AccountKey, server: &str) -> SharedString {
    format!("Pair {} with {server}", account.email).into()
}

impl Pairing {
    /// Pairs the server with the account asked for by the token typed, and goes on; why the
    /// token isn't one is said in place of the note.
    fn pair(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.accounts.first() else {
            return;
        };
        let typed = self.input.read(cx).value().to_string();
        match HostToken::new(&typed, now()) {
            Ok(token) => {
                let server = self.server.to_string();
                accounts::accounts(cx).read(cx).pair(&server, account, Some(&token));
                self.next(window, cx);
            }
            Err(why) => {
                self.refused = Some(why.to_string().into());
                cx.notify();
            }
        }
    }

    /// Goes on to the next account, or closes after the last.
    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.accounts.remove(0);
        if self.accounts.is_empty() {
            return modal::dismiss(window, cx);
        }
        self.refused = None;
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }
}

impl Render for Pairing {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let Some(account) = self.accounts.first() else {
            return div();
        };
        let title = title(account, &self.name);
        let note = self.refused.clone().unwrap_or_else(|| NOTE.into());
        let fits = height(&title, &note, WIDTH, window);
        if (fits - self.fitted).abs() >= 0.5 {
            self.fitted = fits;
            modal::fit_height(fits, window, cx);
        }
        let leave = match self.leave {
            Leave::Skip => Button::new("remote-access-pairing-skip", "Skip", Tone::Plain)
                .on_click(cx.listener(|this, _, window, cx| this.next(window, cx))),
            Leave::Cancel => modal::cancel("remote-access-pairing-cancel"),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(asking(title, note, &self.input, p))
            .child(
                modal::footer(None, p).child(leave).child(
                    Button::new("remote-access-pairing-pair", "Pair", Tone::Primary)
                        .on_click(cx.listener(|this, _, window, cx| this.pair(window, cx))),
                ),
            )
    }
}

/// A server's row, `row`, for the server `member`: open, its Claude accounts, each this Mac keeps
/// and each it's paired with; and while it's paired with none, that it has no Claude account.
pub(super) fn accounts_of(row: SettingRow, member: &Member, cx: &App) -> SettingRow {
    let accounts = accounts::accounts(cx);
    let accounts = accounts.read(cx);
    let server = member.device.to_string();
    let paired = accounts.paired(&server);
    let mut listed: BTreeSet<AccountKey> = accounts.kept_logins().into_iter().collect();
    listed.extend(paired.into_iter().flat_map(|paired| paired.keys().cloned()));
    if listed.is_empty() {
        return row;
    }
    let details = listed.into_iter().map(|account| {
        let token = paired.and_then(|paired| paired.get(&account));
        let id = |what: &str| ElementId::Name(format!("remote-access-{what}-{server}-{}", account.name()).into());
        let line = DetailRow::new(account.email.clone());
        let named = (member.device, member.name.clone());
        match token {
            Some(token) => line
                .beside(div().text_sm().child(format!("Until {}", day(token.expires_at()))))
                .beside(PillButton::new(id("unpair"), "Unpair").on_click(move |_, _, cx| {
                    let server = named.0.to_string();
                    accounts::accounts(cx).read(cx).pair(&server, &account, None);
                })),
            None => line.beside(PillButton::new(id("pair"), "Pair").on_click(
                move |_, window, cx| {
                    open(named.clone(), vec![account.clone()], Leave::Cancel, window, cx);
                },
            )),
        }
    });
    row.details(format!("remote-access-accounts-{server}"), details.collect::<Vec<_>>())
}

/// Whether the server `member` is paired with no Claude account, so runs none.
pub(super) fn runs_none(member: &Member, cx: &App) -> bool {
    accounts::accounts(cx).read(cx).paired(&member.device.to_string()).is_none()
}

/// The day of `at`, seconds since the epoch, here: "7 Dec 2027".
fn day(at: f64) -> String {
    chrono::DateTime::from_timestamp(at as i64, 0).map_or_else(String::new, |at| {
        at.with_timezone(&chrono::Local).format("%-d %b %Y").to_string()
    })
}
