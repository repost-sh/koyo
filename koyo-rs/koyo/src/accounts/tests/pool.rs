//! The pool's Claude accounts as the window takes part in them (`docs/hosts.md` 5.2, H15), on the
//! sandbox's Keychain and endpoints, with the receiving end of the window's writes standing in for
//! the gateway: what the window writes is given back to it as the gateway gives its followers
//! what it took; another device's writes are said to the window as the gateway would give them.

use std::sync::mpsc::{self, Receiver};

use gpui_kit::{Entity, TestAppContext};
use koyo_accounts::env::Clock as _;
use koyo_accounts::pool::{AccountKey, HostToken, PoolAccount, PoolUsage, Write};
use koyo_accounts::testing::Sandbox;
use koyo_agent::protocol::limits::{AccountLimits, LimitStatus};
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE, USAGE};
use koyo_gateway_control::{Key, Kind};
use serde_json::json;

use super::super::button;
use super::super::pool::Pool;
use super::{USAGE as USAGE_URL, kept, on, slot, two_kept, usage, window};
use crate::accounts::{Accounts, Job, limits_heard, words};
use crate::pool_records::{Heard, Said};
use crate::settings;
use koyo_accounts::paths::CLAUDE_CODE_KEYCHAIN_SERVICE;

fn key(email: &str) -> AccountKey {
    AccountKey {
        email: email.to_owned(),
        organization_uuid: "org-acme".to_owned(),
    }
}

/// The accounts on `sandbox`, following a pool whose gateway gave every kind of record whole,
/// none yet; and where the window's writes come, which a gateway would take.
fn pooled(sandbox: &Sandbox, cx: &mut TestAppContext) -> (Entity<Accounts>, Receiver<Vec<Write>>) {
    let accounts = on(sandbox, cx);
    let (writes, written) = mpsc::channel();
    accounts.update(cx, |accounts, _| accounts.pool = Some(Pool::new(writes)));
    heard(&accounts, Heard::Held(Vec::new()), cx);
    (accounts, written)
}

fn heard(accounts: &Entity<Accounts>, heard: Heard, cx: &mut TestAppContext) {
    accounts.update(cx, |accounts, cx| accounts.pool_heard(heard, cx));
    cx.run_until_parked();
}

/// What the window wrote since this was asked last, which the gateway gives back to it.
fn given_back(
    accounts: &Entity<Accounts>,
    gateway: &Receiver<Vec<Write>>,
    cx: &mut TestAppContext,
) -> Vec<Write> {
    let written: Vec<Write> = gateway.try_iter().flatten().collect();
    let said = written.iter().map(said_back).collect();
    heard(accounts, Heard::Taken(said), cx);
    written
}

/// A write, as the gateway gives it back to its followers.
fn said_back(write: &Write) -> Said {
    Said {
        key: write.key.clone(),
        bytes: write.value.clone(),
    }
}

/// Another device's record of `kind` named `name`, saying `value`.
fn elsewhere(
    accounts: &Entity<Accounts>,
    kind: Kind,
    name: &str,
    value: Vec<u8>,
    cx: &mut TestAppContext,
) {
    let said = Said {
        key: Key {
            kind,
            name: name.parse().unwrap(),
        },
        bytes: Some(value),
    };
    heard(accounts, Heard::Taken(vec![said]), cx);
}

/// Another device chose `email`'s account.
fn chosen_elsewhere(accounts: &Entity<Accounts>, email: &str, cx: &mut TestAppContext) {
    let said = said_back(&Write::in_use(&key(email)));
    heard(accounts, Heard::Taken(vec![said]), cx);
}

/// The account in use `writes` name, the last of them.
fn in_use(writes: &[Write]) -> Option<AccountKey> {
    (writes.iter().rev())
        .find(|write| write.key.kind == ACCOUNT_IN_USE)
        .and_then(|write| AccountKey::decode(write.value.as_deref()?))
}

fn names(writes: &[Write], kind: &Kind) -> Vec<String> {
    (writes.iter())
        .filter(|write| write.key.kind == *kind)
        .map(|write| write.key.name.as_str().to_owned())
        .collect()
}

fn macs_login(sandbox: &Sandbox) -> String {
    sandbox
        .security
        .get(CLAUDE_CODE_KEYCHAIN_SERVICE, "tester")
        .unwrap()
}

#[gpui_kit::test]
fn the_accounts_and_a_switch_are_recorded_for_every_device(cx: &mut TestAppContext) {
    let sandbox = two_kept();
    sandbox.http.queue_json(USAGE_URL, 200, &usage(41.));
    let (accounts, gateway) = pooled(&sandbox, cx);
    let first = given_back(&accounts, &gateway, cx);
    let (ana, bob) = (key("ana@example.com"), key("bob@example.com"));
    assert_eq!(names(&first, &ACCOUNT), [ana.name(), bob.name()]);
    assert!(
        (first.iter())
            .filter(|write| write.key.kind == ACCOUNT)
            .all(|write| PoolAccount::decode(write.value.as_deref().unwrap())
                .unwrap()
                .token
                .is_none())
    );
    assert_eq!(names(&first, &USAGE), [ana.name()]);
    assert_eq!(
        in_use(&first),
        Some(ana),
        "the Mac's login, while the pool named none"
    );

    sandbox.http.queue_json(USAGE_URL, 200, &usage(7.));
    accounts.update(cx, |accounts, cx| {
        accounts.ask(Job::Switch(slot("2", "bob@example.com")), cx);
    });
    cx.run_until_parked();
    let switched = given_back(&accounts, &gateway, cx);
    assert_eq!(in_use(&switched), Some(bob));
    accounts.read_with(cx, |accounts, _| {
        let row = accounts.view.in_use().unwrap();
        assert_eq!((row.email.as_ref(), row.active), ("bob@example.com", true));
    });
}

#[gpui_kit::test]
fn a_choice_made_elsewhere_moves_the_macs_login_only_to_a_login_koyo_keeps(
    cx: &mut TestAppContext,
) {
    let sandbox = two_kept();
    sandbox.http.queue_json(USAGE_URL, 200, &usage(41.));
    sandbox.http.queue_json(USAGE_URL, 200, &usage(7.));
    let (accounts, gateway) = pooled(&sandbox, cx);
    given_back(&accounts, &gateway, cx);

    chosen_elsewhere(&accounts, "bob@example.com", cx);
    assert!(macs_login(&sandbox).contains("sk-ant-oat01-bob@example.com"));
    assert_eq!(
        in_use(&given_back(&accounts, &gateway, cx)),
        None,
        "followed, not chosen again"
    );

    let carl = PoolAccount {
        key: key("carl@example.com"),
        account_uuid: "uuid-carl".to_owned(),
        organization_name: "Acme".to_owned(),
        token: None,
    };
    elsewhere(&accounts, ACCOUNT, &carl.key.name(), carl.encode(), cx);
    chosen_elsewhere(&accounts, "carl@example.com", cx);
    assert!(
        macs_login(&sandbox).contains("sk-ant-oat01-bob@example.com"),
        "carl isn't kept here"
    );
    accounts.read_with(cx, |accounts, _| {
        let row = accounts.view.in_use().unwrap();
        assert_eq!(row.email.as_ref(), "carl@example.com");
        assert!(!row.kept() && !row.active);
        assert_eq!(
            accounts.view.active().unwrap().email.as_ref(),
            "bob@example.com"
        );
        let ringed: Vec<_> = (button::gauged(&accounts.view).into_iter())
            .map(|(_, row)| row.email.as_ref())
            .collect();
        assert_eq!(ringed, ["carl@example.com"], "the ring, as the dot");
    });
}

#[gpui_kit::test]
fn of_two_switches_the_later_one_holds(cx: &mut TestAppContext) {
    let sandbox = two_kept();
    sandbox.http.queue_json(USAGE_URL, 200, &usage(41.));
    sandbox.http.queue_json(USAGE_URL, 200, &usage(7.));
    let (accounts, gateway) = pooled(&sandbox, cx);
    given_back(&accounts, &gateway, cx);
    accounts.update(cx, |accounts, cx| {
        accounts.ask(Job::Switch(slot("2", "bob@example.com")), cx);
    });
    cx.run_until_parked();
    given_back(&accounts, &gateway, cx);
    chosen_elsewhere(&accounts, "ana@example.com", cx);
    assert!(macs_login(&sandbox).contains("sk-ant-oat01-ana@example.com"));
    accounts.read_with(cx, |accounts, _| {
        assert_eq!(
            accounts.view.in_use().unwrap().email.as_ref(),
            "ana@example.com"
        );
    });
}

#[gpui_kit::test]
fn auto_switch_moves_on_the_pools_readings_and_names_the_account_in_use(cx: &mut TestAppContext) {
    let sandbox = two_kept();
    sandbox.http.queue_json(USAGE_URL, 200, &usage(41.));
    let (accounts, gateway) = pooled(&sandbox, cx);
    given_back(&accounts, &gateway, cx);
    sandbox.clock.advance(5.);
    let measured_at = sandbox.clock.now();
    for (email, week) in [("ana@example.com", 95.), ("bob@example.com", 10.)] {
        let reading = PoolUsage {
            measured_at,
            usage: json!({"seven_day": {"pct": week, "resets_at": "2099-01-05T00:00:00+00:00"}})
                .as_object()
                .unwrap()
                .clone(),
        };
        elsewhere(&accounts, USAGE, &key(email).name(), reading.encode(), cx);
    }
    cx.update(|cx| settings::update(cx, |settings| settings.accounts.auto_switch = true));
    cx.run_until_parked();
    assert!(macs_login(&sandbox).contains("sk-ant-oat01-bob@example.com"));
    assert_eq!(
        in_use(&given_back(&accounts, &gateway, cx)),
        Some(key("bob@example.com"))
    );
    assert_eq!(
        sandbox.http.requests_to(USAGE_URL).len(),
        1,
        "the pool's, not fetched"
    );
}

#[gpui_kit::test]
fn a_hosts_limits_are_the_account_in_uses_reading(cx: &mut TestAppContext) {
    let sandbox = kept();
    sandbox.http.queue_json(USAGE_URL, 200, &usage(41.));
    let (accounts, gateway) = pooled(&sandbox, cx);
    given_back(&accounts, &gateway, cx);
    let carl = PoolAccount {
        key: key("carl@example.com"),
        account_uuid: "uuid-carl".to_owned(),
        organization_name: String::new(),
        token: None,
    };
    elsewhere(&accounts, ACCOUNT, &carl.key.name(), carl.encode(), cx);
    chosen_elsewhere(&accounts, "carl@example.com", cx);
    let limits = AccountLimits {
        provider: "claude".into(),
        status: LimitStatus::Allowed,
        window: None,
        utilization: None,
        resets_at: None,
        five_hour: Some(window(0.2)),
        seven_day: Some(window(0.83)),
        seven_day_overage_included: None,
    };
    cx.update(|cx| limits_heard(&limits, cx));
    cx.run_until_parked();
    let recorded = given_back(&accounts, &gateway, cx);
    let reading = (recorded.iter())
        .find(|write| write.key.kind == USAGE && write.key.name.as_str() == carl.key.name())
        .and_then(|write| PoolUsage::decode(write.value.as_deref()?))
        .unwrap();
    assert_eq!(reading.usage["seven_day"]["pct"], json!(83.));
    accounts.read_with(cx, |accounts, _| {
        let row = accounts.view.in_use().unwrap();
        assert_eq!(
            (row.email.as_ref(), row.bars[0].percent),
            ("carl@example.com", Some(83.))
        );
    });
}

#[gpui_kit::test]
fn a_token_for_hosts_is_kept_in_the_accounts_record_alone(cx: &mut TestAppContext) {
    let sandbox = kept();
    sandbox.http.queue_json(USAGE_URL, 200, &usage(41.));
    let (accounts, gateway) = pooled(&sandbox, cx);
    given_back(&accounts, &gateway, cx);
    let ana = key("ana@example.com").name();
    assert_eq!(
        HostToken::new("hello", 0.).unwrap_err().to_string(),
        "That isn't a token claude setup-token prints: those start with sk-ant-oat."
    );
    let pasted = " sk-ant-oat01-stand-in_FOR-tests \n";
    let token = HostToken::new(pasted, sandbox.clock.now()).unwrap();
    accounts.read_with(cx, |accounts, _| accounts.give_token(&ana, Some(token)));
    let given = given_back(&accounts, &gateway, cx);
    let recorded = PoolAccount::decode(given[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(
        recorded.token.unwrap().secret(),
        "sk-ant-oat01-stand-in_FOR-tests"
    );
    accounts.read_with(cx, |accounts, _| {
        let row = accounts.view.in_use().unwrap();
        let said = words::for_hosts(row).unwrap();
        assert!(said.starts_with("Token for hosts until "), "{said}");
        let token = words::token(row).unwrap();
        assert!(token.starts_with("token for hosts until "), "{token}");
    });
    assert!(!kept_anywhere(sandbox.root(), "stand-in_FOR-tests"));

    accounts.read_with(cx, |accounts, _| accounts.give_token(&ana, None));
    let removed = given_back(&accounts, &gateway, cx);
    assert!(
        PoolAccount::decode(removed[0].value.as_deref().unwrap())
            .unwrap()
            .token
            .is_none()
    );
    accounts.read_with(cx, |accounts, _| {
        let said = words::for_hosts(accounts.view.in_use().unwrap());
        assert_eq!(said.as_deref(), Some("No token for hosts"));
    });
}

/// Whether a file under `dir` holds `text`.
fn kept_anywhere(dir: &std::path::Path, text: &str) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|entry| {
        let path = entry.path();
        if path.is_dir() {
            kept_anywhere(&path, text)
        } else {
            std::fs::read(&path).is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(text))
        }
    })
}
