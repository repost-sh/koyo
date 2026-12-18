//! The accounts as the app shows them and does what the person asks, on a pool whose gateway is
//! the test (`pool.rs`): a click in the panel names the account in use for every device, and an
//! account's reading is the pool's, which the device a chat runs on records, the window writing
//! none.

use std::sync::mpsc::Receiver;

use gpui_kit::{TestAppContext, VisualTestContext, px, size};
use koyo_accounts::pool::{PoolUsage, Scope, Window, Write};
use koyo_agent::ids::Time;
use koyo_agent::limits::{AccountLimits, LimitStatus, LimitWindow};
use koyo_gateway_control::kinds::ACCOUNT_IN_USE;

use self::pool::{ana_and_bob, given_back, pool_on};
use super::*;
use crate::test_support::{Blank, in_window, shell_on};

mod google;
mod groups;
mod layout;
pub(crate) mod pool;

/// The accounts, with the app's globals made, following no pool yet.
pub(crate) fn on(cx: &mut TestAppContext) -> Entity<Accounts> {
    cx.update(crate::test_support::init);
    cx.run_until_parked();
    cx.update(|cx| accounts(cx))
}

/// The app's accounts following a pool with ana's and bob's accounts, ana's in use; and where
/// their writes come, which a gateway would take.
pub(crate) fn two_in_pool(
    cx: &mut TestAppContext,
) -> (Entity<Accounts>, Receiver<super::pool::Batch>) {
    let accounts = cx.update(|cx| accounts(cx));
    let gateway = pool_on(&accounts, &ana_and_bob(), cx);
    (accounts, gateway)
}

fn bars(row: &Row) -> Vec<(&str, Option<f64>)> {
    (row.bars.iter())
        .map(|bar| (bar.label.as_ref(), bar.percent))
        .collect()
}

fn row<'a>(accounts: &'a Accounts, email: &str) -> &'a Row {
    (accounts.view.rows.iter())
        .find(|row| row.email.as_ref() == email)
        .unwrap()
}

/// Opens the panel over a blank window, and gives the panel's window.
fn open_panel(accounts: &Entity<Accounts>, cx: &mut TestAppContext) -> AnyWindowHandle {
    let (parent, _) = in_window(size(px(400.), px(300.)), cx, |_, cx| cx.new(|_| Blank));
    parent
        .update(cx, |_, window, cx| {
            accounts.update(cx, |accounts, cx| accounts.toggle_panel(window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    (cx.windows().into_iter())
        .find(|each| *each != parent)
        .unwrap()
}

#[gpui_kit::test]
fn a_click_on_another_account_makes_it_the_one_in_use_for_every_device(cx: &mut TestAppContext) {
    on(cx);
    let (accounts, gateway) = two_in_pool(cx);
    let panel = open_panel(&accounts, cx);
    let cx = &mut VisualTestContext::from_window(panel, cx);
    cx.run_until_parked();
    let bob = cx.debug_bounds("accounts-row-bob@example.com").unwrap();
    cx.simulate_click(bob.center(), gpui_kit::Modifiers::none());
    cx.run_until_parked();
    let written = given_back(&accounts, &gateway, cx);
    let chosen: Vec<_> = (written.iter())
        .filter(|write| write.key.kind == ACCOUNT_IN_USE)
        .map(|write| write.value.clone())
        .collect();
    assert_eq!(chosen, [Some(b"bob@example.com".to_vec())]);
    accounts.read_with(cx, |accounts, _| {
        let in_use = accounts.view.in_use_for(Provider::Anthropic).unwrap();
        assert_eq!(in_use.email.as_ref(), "bob@example.com");
    });
}

#[gpui_kit::test]
fn a_switch_the_gateway_didnt_take_is_told_over_the_window(cx: &mut TestAppContext) {
    let (window, _, _) = shell_on("accounts-switch", cx);
    let (accounts, gateway) = two_in_pool(cx);
    let bob = accounts.read_with(cx, |accounts, _| row(accounts, "bob@example.com").clone());
    accounts.update(cx, |accounts, cx| accounts.pick(&bob, window, cx));
    cx.run_until_parked();
    assert!(cx.read(crate::modal::window).is_none(), "nothing said yet");
    let written = pool::refused(&gateway, "Koyo can't reach its gateway: gone.", cx);
    assert_eq!(written.len(), 1);
    assert!(cx.read(crate::modal::window).is_some(), "the person told");
    accounts.read_with(cx, |accounts, _| {
        let in_use = accounts.view.in_use_for(Provider::Anthropic).unwrap();
        assert_eq!(in_use.email.as_ref(), "ana@example.com");
    });
}

fn window(utilization: f64) -> LimitWindow {
    LimitWindow {
        utilization,
        resets_at: Time("2099-01-05T00:00:00Z".into()),
        status: None,
    }
}

/// What a Claude chat started as `account` says of its limits.
fn limits(account: Option<&str>) -> AccountLimits {
    AccountLimits {
        provider: "claude".into(),
        account: account.map(str::to_owned),
        status: LimitStatus::Allowed,
        window: None,
        utilization: None,
        resets_at: None,
        five_hour: Some(window(0.2)),
        seven_day: Some(window(0.4567)),
    }
}

/// A reading heard at `measured_at` of the five hours and the week, `used` of each, and of a
/// limit of Fable's alone that resets with the week.
fn reading(measured_at: f64, five_hours: (f64, f64), week: (f64, f64)) -> PoolUsage {
    let window = |(used, resets_at)| Window {
        utilization: used,
        resets_at,
    };
    PoolUsage {
        measured_at,
        five_hour: Some(window(five_hours)),
        seven_day: Some(window(week)),
        scopes: vec![Scope {
            id: "264d05e766ec".into(),
            window: window((0.875, week.1)),
            models: ["Fable 5.2".to_owned()].into(),
        }],
    }
}

/// `accounts` hears the pool's record of `email`'s usage say `usage`, as another device wrote it.
fn usage_heard(accounts: &Entity<Accounts>, email: &str, usage: &PoolUsage, cx: &mut TestAppContext) {
    let elsewhere = Write::usage(&pool::email(email), Some(usage));
    let said = vec![pool::said_back(&elsewhere)];
    pool::heard(accounts, crate::pool_records::Heard::Taken(said), cx);
}

#[gpui_kit::test]
fn an_accounts_reading_is_the_pools_which_a_chat_here_writes_none_of(cx: &mut TestAppContext) {
    on(cx);
    let (accounts, gateway) = two_in_pool(cx);
    cx.update(|cx| limits_heard(&limits(Some("bob@example.com")), true, cx));
    cx.run_until_parked();
    assert!(given_back(&accounts, &gateway, cx).is_empty(), "the window wrote a reading");

    let now = now();
    let bobs = reading(now, (0.25, now + 3600.), (0.375, now + 86_400.));
    usage_heard(&accounts, "bob@example.com", &bobs, cx);
    accounts.read_with(cx, |accounts, _| {
        let bob = row(accounts, "bob@example.com");
        let shown = [("7 days", Some(37.5)), ("5 hours", Some(25.)), ("Fable 5.2", Some(87.5))];
        assert_eq!(bars(bob), shown);
        assert_eq!(bob.measured_at, Some(now));
        assert!(row(accounts, "ana@example.com").bars.is_empty(), "ana's isn't bob's");
    });
}

#[gpui_kit::test]
fn a_reading_past_its_windows_reset_shows_them_empty(cx: &mut TestAppContext) {
    on(cx);
    let (accounts, _gateway) = two_in_pool(cx);
    let now = now();
    let anas = reading(now - 6. * 3600., (0.97, now - 3600.), (0.64, now - 60.));
    usage_heard(&accounts, "ana@example.com", &anas, cx);
    accounts.read_with(cx, |accounts, _| {
        let ana = row(accounts, "ana@example.com");
        let shown: Vec<_> = (ana.bars.iter())
            .map(|bar| (bar.label.as_ref(), bar.as_of(now).percent, bar.used(now)))
            .collect();
        let empty = Some(0.);
        let fables = ("Fable 5.2", empty, empty);
        assert_eq!(shown, [("7 days", empty, empty), ("5 hours", empty, empty), fables]);
        let resets: Vec<_> = ana.bars.iter().map(|bar| bar.as_of(now).resets_at).collect();
        assert_eq!(resets, [None, None, None], "no reset till a reply says one");
    });
}
