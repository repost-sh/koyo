//! The pool's accounts on a sandbox: two logins kept as the person keeps them, signed in with
//! Claude Code and added through the switcher, and the pool as the records a device follows.

#![expect(
    clippy::float_cmp,
    reason = "the times compared are the sandbox clock's own, carried through unchanged"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt as _;

use koyo_gateway_wire::DeviceId;
use koyo_gateway_wire::kinds::CLAUDE_TOKEN;
use serde_json::{Map, Value, json};

use super::*;
use crate::Clock as _;
use crate::Vars;
use crate::paths::{self, CLAUDE_CODE_KEYCHAIN_SERVICE};
use crate::switcher::{AccountsSnapshot, Fetch, LiveLimits, LiveWindow, Switcher};
use crate::testing::Sandbox;

/// Signs `sandbox`'s Mac in to Claude Code as `email` of Acme.
fn sign_in(sandbox: &Sandbox, email: &str) {
    let expires = (sandbox.clock.now() + 86_400.) * 1000.;
    let credential = json!({"claudeAiOauth": {
        "accessToken": format!("sk-ant-oat01-{email}"),
        "refreshToken": format!("sk-ant-ort01-{email}"),
        "expiresAt": expires, "scopes": ["user:inference", "user:profile"],
    }});
    sandbox.security.set(
        CLAUDE_CODE_KEYCHAIN_SERVICE,
        "tester",
        &credential.to_string(),
    );
    let config = json!({"oauthAccount": {
        "emailAddress": email, "organizationName": "Acme",
        "organizationUuid": "org-acme", "accountUuid": format!("uuid-{email}"),
    }});
    std::fs::write(
        paths::global_config_path(&sandbox.env()),
        config.to_string(),
    )
    .unwrap();
}

/// Koyo keeps ana (1) and bob (2); ana's the Mac's login.
fn two_kept() -> (Sandbox, Switcher) {
    let sandbox = Sandbox::new();
    sign_in(&sandbox, "ana@example.com");
    let switcher = Switcher::new(sandbox.env());
    switcher.add_account().unwrap();
    sign_in(&sandbox, "bob@example.com");
    switcher.add_account().unwrap();
    switcher.switch_to("1").unwrap();
    (sandbox, switcher)
}

fn key(email: &str) -> AccountKey {
    AccountKey {
        email: email.to_owned(),
        organization_uuid: "org-acme".to_owned(),
    }
}

fn reading(week: f64) -> Map<String, Value> {
    let reading = json!({
        "five_hour": {"pct": 12.0, "resets_at": "2099-01-01T00:00:00+00:00"},
        "seven_day": {"pct": week, "resets_at": "2099-01-05T00:00:00+00:00"},
    });
    reading.as_object().unwrap().clone()
}

fn snapshot(switcher: &Switcher) -> AccountsSnapshot {
    let none = BTreeSet::new();
    let fetch = Fetch::Only {
        only: &none,
        scheduled: false,
    };
    switcher.accounts_snapshot(fetch).unwrap()
}

fn written(writes: &[Write]) -> Vec<String> {
    writes.iter().map(|write| write.key.to_string()).collect()
}

#[test]
fn an_account_is_named_by_its_email_and_organisation_and_read_back() {
    let personal = AccountKey {
        email: "ana@example.com".to_owned(),
        organization_uuid: String::new(),
    };
    assert_eq!(personal.name(), "ana@example.com/");
    assert_eq!(AccountKey::from_name(&personal.name()), Some(personal));
    assert_eq!(key("bob@example.com").name(), "bob@example.com/org-acme");
    assert_eq!(AccountKey::from_name("no-slash"), None);
    assert_eq!(
        AccountKey::decode(&key("ana@example.com").encode()),
        Some(key("ana@example.com"))
    );
}

#[test]
fn a_token_is_what_setup_token_prints_and_is_never_shown() {
    let token = HostToken::new("  sk-ant-oat01-AbC_d-9 \n", 1_800_000_000.).unwrap();
    assert_eq!(token.secret(), "sk-ant-oat01-AbC_d-9");
    assert_eq!(token.expires_at(), 1_800_000_000. + values::TOKEN_LIFE_S);
    assert!(!format!("{token:?}").contains("sk-ant"));
    assert_eq!(HostToken::new(" ", 0.), Err(TokenRefused::Empty));
    for pasted in [
        "sk-ant-api03-key",
        "sk-ant-ort01-refresh",
        "sk-ant-oat01 two",
        "hello",
    ] {
        assert_eq!(
            HostToken::new(pasted, 0.),
            Err(TokenRefused::NotAToken),
            "{pasted}"
        );
    }
    assert_eq!(HostToken::decode(&token.encode()), Some(token.clone()));
    let name = token_name(DeviceId::from_bytes([1; 32]), &key("ana@example.com"));
    let write = Write::of(CLAUDE_TOKEN, &name, Some(token.encode()));
    assert!(!format!("{write:?}").contains("sk-ant"));
}

#[test]
fn a_server_runs_as_the_account_in_use_where_it_holds_its_token_and_stays_put_where_it_doesnt() {
    let mut pool = PoolView::default();
    let (one, two) = (DeviceId::from_bytes([1; 32]), DeviceId::from_bytes([2; 32]));
    let (ana, bob, carl) = (key("ana@example.com"), key("bob@example.com"), key("carl@example.com"));
    let pair = |pool: &mut PoolView, server: DeviceId, account: &AccountKey, secret: Option<&str>| {
        let token = secret.map(|secret| HostToken::new(secret, 1.).unwrap().encode());
        let write = Write::of(CLAUDE_TOKEN, &token_name(server, account), token).unwrap();
        pool.take(&write.key, write.value.as_deref());
    };
    let runs = |pool: &PoolView, running: Option<&AccountKey>| {
        server_login(pool, one, running).map(|(key, token)| (key.clone(), token.secret().to_owned()))
    };
    assert_eq!(runs(&pool, None), None, "it holds none");

    pair(&mut pool, one, &ana, Some("sk-ant-oat01-ana"));
    pair(&mut pool, one, &bob, Some("sk-ant-oat01-bob"));
    pair(&mut pool, two, &carl, Some("sk-ant-oat01-carl"));
    assert_eq!(runs(&pool, None), Some((ana.clone(), "sk-ant-oat01-ana".to_owned())));

    pool.in_use = Some(bob.clone());
    assert_eq!(runs(&pool, Some(&ana)), Some((bob.clone(), "sk-ant-oat01-bob".to_owned())));

    pool.in_use = Some(carl);
    assert_eq!(
        runs(&pool, Some(&bob)),
        Some((bob.clone(), "sk-ant-oat01-bob".to_owned())),
        "carl's token is the other server's, not this one's"
    );

    pair(&mut pool, one, &bob, None);
    assert_eq!(runs(&pool, Some(&bob)), Some((ana.clone(), "sk-ant-oat01-ana".to_owned())));
    pair(&mut pool, one, &ana, None);
    assert_eq!(runs(&pool, Some(&ana)), None);
    assert_eq!(pool.tokens.keys().collect::<Vec<_>>(), [&two]);
}

#[test]
fn the_machines_login_is_read_where_claude_config_dir_puts_it() {
    let sandbox = Sandbox::new();
    let profile = sandbox.root().join("profile");
    std::fs::create_dir_all(&profile).unwrap();
    let config = json!({"oauthAccount": {"emailAddress": "cy@example.com"}});
    std::fs::write(profile.join(".claude.json"), config.to_string()).unwrap();
    let vars = Vars {
        claude_config_dir: Some(profile.to_string_lossy().into_owned()),
        ..Vars::default()
    };
    let login = machine_login(&sandbox.home(), &vars).unwrap();
    assert_eq!(
        (login.email.as_str(), login.organization_uuid.as_str()),
        ("cy@example.com", "")
    );
}

#[test]
fn a_device_records_the_accounts_the_pool_lacks_and_leaves_one_it_has() {
    let (_sandbox, switcher) = two_kept();
    let mut pool = PoolView::default();
    let writes = records_of(&snapshot(&switcher), &pool);
    assert_eq!(
        written(&writes),
        [
            "account/ana@example.com/org-acme",
            "account/bob@example.com/org-acme"
        ]
    );
    let ana = PoolAccount::decode(writes[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(ana.account_uuid, "uuid-ana@example.com");
    pool.accounts.insert(ana.key.name(), ana);
    let writes = records_of(&snapshot(&switcher), &pool);
    assert_eq!(written(&writes), ["account/bob@example.com/org-acme"]);
}

#[test]
fn a_reading_is_recorded_when_later_than_the_pools_and_one_taken_in_isnt_recorded_back() {
    let (sandbox, switcher) = two_kept();
    let ana = key("ana@example.com").name();
    let now = sandbox.clock.now();
    let mut pool = PoolView::default();
    for account in snapshot(&switcher).accounts {
        let key = AccountKey::of(&account.slot.identity);
        pool.accounts.insert(
            key.name(),
            PoolAccount {
                key,
                account_uuid: String::new(),
                organization_name: String::new(),
            },
        );
    }
    let measured = |week: f64, at: f64| PoolUsage {
        measured_at: at,
        usage: reading(week),
    };
    pool.usage.insert(ana.clone(), measured(95., now - 60.));
    let taken = switcher.adopt_pool_readings(&pool.usage).unwrap();
    assert_eq!(taken, BTreeSet::from(["1".to_owned()]));
    let shown = snapshot(&switcher);
    let ana_usage = &shown.accounts[0].usage;
    assert_eq!(
        ana_usage.last_good.as_ref().unwrap()["seven_day"]["pct"],
        json!(95.)
    );
    assert!(
        records_of(&shown, &pool).is_empty(),
        "a reading taken in isn't recorded back"
    );
    let path = crate::usage_store::UsageStore::new(&sandbox.env()).path;
    let stored = || std::fs::metadata(&path).unwrap().ino();
    let before = stored();
    let older = BTreeMap::from([(ana, measured(10., now - 600.))]);
    assert!(switcher.adopt_pool_readings(&older).unwrap().is_empty());
    assert!(
        switcher.adopt_pool_readings(&pool.usage).unwrap().is_empty(),
        "the same reading again"
    );
    assert_eq!(stored(), before, "nothing taken in, so nothing written");
    let limits = LiveLimits {
        five_hour: None,
        seven_day: Some(LiveWindow {
            utilization_fraction: 0.97,
            resets_at: Some(now + 86_400.),
        }),
        seven_day_overage_included: None,
    };
    switcher.adopt_live_limits(limits).unwrap().unwrap();
    let writes = records_of(&snapshot(&switcher), &pool);
    assert_eq!(written(&writes), ["usage/ana@example.com/org-acme"]);
    let recorded = PoolUsage::decode(writes[0].value.as_deref().unwrap()).unwrap();
    assert_eq!(recorded.measured_at, now);
    assert_eq!(recorded.usage["seven_day"]["pct"], json!(97.));
}

#[test]
fn a_choice_is_followed_where_this_device_keeps_the_login() {
    let (_sandbox, switcher) = two_kept();
    let roster = switcher.roster().unwrap();
    assert_eq!(
        to_follow(&roster, &key("bob@example.com")).as_deref(),
        Some("2")
    );
    assert_eq!(
        to_follow(&roster, &key("ana@example.com")),
        None,
        "already the login"
    );
    assert_eq!(
        to_follow(&roster, &key("cy@example.com")),
        None,
        "not kept here"
    );
}

#[test]
fn auto_switch_watches_the_pools_choice() {
    let (_sandbox, switcher) = two_kept();
    let roster = switcher.roster().unwrap();
    assert_eq!(roster.in_use.as_deref(), Some("1"), "no pool: the Mac's login");
    switcher.set_choice(Some(key("bob@example.com")));
    let roster = switcher.roster().unwrap();
    assert_eq!(roster.in_use.as_deref(), Some("2"));
    assert_eq!(roster.current.as_deref(), Some("1"), "the Mac's login stays");
    let shown = snapshot(&switcher);
    let in_use: Vec<bool> = shown.accounts.iter().map(|account| account.in_use).collect();
    assert_eq!(in_use, [false, true]);
    switcher.set_choice(Some(key("cy@example.com")));
    let roster = switcher.roster().unwrap();
    assert_eq!(
        roster.in_use, None,
        "an account another device keeps is its to watch"
    );
}
