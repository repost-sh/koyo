//! The accounts as the app shows them and does what the person asks, on a pool whose gateway is
//! the test (`pool.rs`): a click in the panel names the account in use for every device, and a
//! Claude chat's limits, from a chat on any host, are the reading of the account its process was
//! started as, recorded for every device.

use std::sync::mpsc::Receiver;

use gpui_kit::{TestAppContext, VisualTestContext, px, size};
use koyo_accounts::pool::{PoolUsage, Write};
use koyo_agent::protocol::ids::Time;
use koyo_agent::protocol::limits::{AccountLimits, LimitStatus, LimitWindow};
use koyo_gateway_control::kinds::{ACCOUNT_IN_USE, USAGE};
use serde_json::json;

use self::pool::{ana_and_bob, email, given_back, pool_on};
use super::*;
use crate::test_support::{Blank, in_window};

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
pub(crate) fn two_in_pool(cx: &mut TestAppContext) -> (Entity<Accounts>, Receiver<Vec<Write>>) {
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
fn open_panel(accounts: &Entity<Accounts>, cx: &mut TestAppContext) -> gpui_kit::AnyWindowHandle {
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
        seven_day_overage_included: Some(window(0.9)),
    }
}

#[gpui_kit::test]
fn a_claude_chats_limits_on_any_host_are_its_accounts_reading_for_every_device(
    cx: &mut TestAppContext,
) {
    on(cx);
    let (accounts, gateway) = two_in_pool(cx);
    cx.update(|cx| limits_heard(&limits(None), true, cx));
    cx.update(|cx| limits_heard(&limits(Some("dee@example.com")), true, cx));
    cx.run_until_parked();
    assert!(given_back(&accounts, &gateway, cx).is_empty(), "no account of the pool's");

    cx.update(|cx| limits_heard(&limits(Some("bob@example.com")), false, cx));
    cx.run_until_parked();
    let written = given_back(&accounts, &gateway, cx);
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].key.kind, USAGE);
    assert_eq!(written[0].key.name.as_str(), "bob@example.com");
    let reading = PoolUsage::decode(written[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(reading.usage["seven_day"]["pct"], json!(45.67));
    accounts.read_with(cx, |accounts, _| {
        let bob = row(accounts, "bob@example.com");
        let shown = [("7 days", Some(45.67)), ("5 hours", Some(20.)), ("Fable", Some(90.))];
        assert_eq!(bars(bob), shown);
        assert!(row(accounts, "ana@example.com").bars.is_empty(), "ana's isn't bob's");
    });
}

#[gpui_kit::test]
fn a_reading_past_its_windows_reset_shows_them_empty(cx: &mut TestAppContext) {
    on(cx);
    let (accounts, _gateway) = two_in_pool(cx);
    let now = now();
    let at = |ago: f64| {
        let at = chrono::DateTime::from_timestamp((now - ago) as i64, 0).unwrap();
        at.to_rfc3339()
    };
    let reading = PoolUsage {
        measured_at: now - 6. * 3600.,
        usage: json!({
            "five_hour": {"pct": 97.0, "resets_at": at(3600.)},
            "seven_day": {"pct": 64.0, "resets_at": at(60.)},
        })
        .as_object()
        .unwrap()
        .clone(),
    };
    let elsewhere = Write::usage(&email("ana@example.com"), Some(&reading));
    let said = vec![pool::said_back(&elsewhere)];
    pool::heard(&accounts, crate::pool_records::Heard::Taken(said), cx);
    accounts.read_with(cx, |accounts, _| {
        let ana = row(accounts, "ana@example.com");
        let shown: Vec<_> = (ana.bars.iter())
            .map(|bar| (bar.label.as_ref(), bar.as_of(now).percent, bar.used(now)))
            .collect();
        assert_eq!(shown, [("7 days", Some(0.), Some(0.)), ("5 hours", Some(0.), Some(0.))]);
        let week = ana.bars[0].as_of(now);
        assert!(week.resets_at.is_some_and(|at| at > now), "it resets a week on");
    });
}
