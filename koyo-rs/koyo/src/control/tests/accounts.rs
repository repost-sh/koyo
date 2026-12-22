//! `accounts_list` as agents read it, through the control pipeline: the pool's accounts,
//! the one in use, when each one's token runs out, and the windows of the reading a chat gave,
//! as of now: one past its reset empty, with no reset. And the person on a phone following them
//! and picking the one in use, which no agent may.

use gpui_kit::TestAppContext;
use koyo_app_api::accounts::{AccountPick, PickableAccounts};
use koyo_app_api::ops::accounts::AccountProvider;
use koyo_app_api::ops::shared::NoInput;
use koyo_app_api::rpc::{Follow as _, FollowAccounts};
use koyo_app_api::{ControlError, ErrorCode};
use koyo_accounts::pool::{Email, PoolUsage, Window, Write};
use serde_json::{Value, json};

use super::pipeline::follow;
use super::{Slot, activity, call, controlled, device, external, slot, taken, terminal};
use crate::accounts;
use crate::accounts::tests::pool::{given_back, heard, refused, said_back};
use crate::accounts::tests::two_in_pool;
use crate::control::accounts::Picking;
use crate::control::activity::ActivityKind;
use crate::control::follows::BATCH;
use crate::control::{Caller, Request, handle};
use crate::pool_records::Heard;
use crate::test_support::repo;

/// `answer` without its accounts' `readAt` and `tokenExpiresAt`, which are when the test ran.
fn timeless(mut answer: Value) -> Value {
    for account in answer["accounts"].as_array_mut().into_iter().flatten() {
        let account = account.as_object_mut().unwrap();
        for stamp in ["readAt", "tokenExpiresAt"] {
            let at = account.remove(stamp);
            assert!(at.is_none_or(|at| at.is_u64()), "{stamp}");
        }
    }
    answer
}

#[gpui_kit::test]
fn agents_list_the_pools_accounts_with_the_one_in_use_and_its_windows(cx: &mut TestAppContext) {
    let root = repo("control-accounts", &[("README.md", "hi\n")]);
    let _rig = controlled("control-accounts", &[&root], cx);
    let (accounts, _gateway) = two_in_pool(cx);
    let resets_at = chrono::Utc::now().timestamp() + 86_400;
    let reading = PoolUsage {
        measured_at: accounts::now(),
        five_hour: Some(Window {
            utilization: 0.875,
            resets_at: accounts::now() - 60.,
        }),
        seven_day: Some(Window {
            utilization: 0.375,
            resets_at: resets_at as f64,
        }),
        scopes: Vec::new(),
    };
    let ana = Email::new("ana@example.com").unwrap();
    let elsewhere = said_back(&Write::usage(&ana, Some(&reading)));
    heard(&accounts, Heard::Taken(vec![elsewhere]), cx);
    let listed = call(&terminal("term_1"), "accounts_list", json!({}), cx).unwrap();
    let resets = u64::try_from(resets_at).unwrap() * 1000;
    assert_eq!(
        timeless(listed),
        json!({"accounts": [
            {"provider": "claude", "name": "ana@example.com", "inUse": true, "windows": [
                { "name": "7 days", "percent": 37.5, "resetsAt": resets },
                { "name": "5 hours", "percent": 0.0 },
            ]},
            {"provider": "claude", "name": "bob@example.com", "inUse": false, "windows": []},
        ]})
    );
}

#[gpui_kit::test]
fn agents_list_google_accounts_beside_claudes(cx: &mut TestAppContext) {
    let root = repo("control-google-accounts", &[("README.md", "hi\n")]);
    let _rig = controlled("control-google-accounts", &[&root], cx);
    cx.update(|cx| {
        accounts::providers_status_heard(
            &[koyo_agent::methods::ProviderStatus {
                provider: "antigravity".into(),
                name: "Google Antigravity".into(),
                state: koyo_agent::methods::ProviderState::Ready,
                executable: Some("/usr/local/bin/agy".into()),
                version: Some("1.5.19".into()),
                account: Some(koyo_agent::methods::Account {
                    email: None,
                    plan: Some("Google AI Ultra".into()),
                }),
                message: None,
                auth_method: Some("oauth-personal".into()),
                install_command: None,
                sign_in_command: None,
                chat_view: Some(koyo_agent::methods::ChatViewStatus {
                    capabilities: koyo_agent::methods::ProviderCapabilities::all(),
                    instructions: None,
                }),
                cli: None,
            }],
            cx,
        );
    });
    cx.run_until_parked();
    let listed = call(&terminal("term_1"), "accounts_list", json!({}), cx).unwrap();
    let google = &listed["accounts"][0];
    assert_eq!(google["provider"], json!("antigravity"));
    assert_eq!(google["plan"], json!("Google AI Ultra"));
    assert_eq!(google["inUse"], json!(true));
    assert_eq!(google["windows"], json!([]), "none read yet");
}

/// `caller`'s pick of the Claude account `id`, as it lands.
fn pick(caller: &Caller, id: &str, cx: &mut TestAppContext) -> Slot<()> {
    let (landed, reply) = slot();
    let picking = Picking {
        caller: caller.clone(),
        pick: AccountPick {
            provider: AccountProvider::Claude,
            id: id.to_owned(),
        },
        reply,
    };
    cx.update(|cx| handle(Request::PickAccount(Box::new(picking)), cx));
    cx.run_until_parked();
    landed
}

/// The account in use, as a follower is told it.
fn in_use(said: koyo_proto::app::v1::FollowAccountsResponse) -> String {
    let said: PickableAccounts = FollowAccounts::follow_output(said).unwrap();
    let mut used = said.accounts.into_iter().filter(|listed| listed.account.in_use);
    let id = used.next().unwrap().id;
    assert!(used.next().is_none(), "one Claude account in use");
    id
}

#[gpui_kit::test]
fn the_person_on_a_phone_follows_the_accounts_and_picks_the_one_in_use(cx: &mut TestAppContext) {
    let root = repo("control-accounts-phone", &[("README.md", "hi\n")]);
    let _rig = controlled("control-accounts-phone", &[&root], cx);
    let (accounts, gateway) = two_in_pool(cx);
    let phone = device("00ff");
    let mut told = follow::<FollowAccounts>(&phone, NoInput {}, cx);
    assert_eq!(in_use(told.borrow_and_update().clone().unwrap()), "ana@example.com");

    let picked = pick(&phone, "bob@example.com", cx);
    assert!(taken(&picked).is_none(), "answered only once the gateway took it");
    assert_eq!(given_back(&accounts, &gateway, cx).len(), 1);
    cx.run_until_parked();
    assert_eq!(taken(&picked), Some(Ok(())));
    cx.executor().advance_clock(BATCH);
    cx.run_until_parked();
    assert_eq!(in_use(told.borrow_and_update().clone().unwrap()), "bob@example.com");

    let picked = pick(&phone, "ana@example.com", cx);
    refused(&gateway, "Koyo can't reach its gateway: gone.", cx);
    let why = taken(&picked).unwrap().unwrap_err();
    assert_eq!(why, ControlError::internal("Koyo can't reach its gateway: gone.").retryable(true));
    let gone = taken(&pick(&phone, "eve@example.com", cx)).unwrap().unwrap_err();
    assert_eq!(gone.code, ErrorCode::NotFound);
    let logged: Vec<_> = (activity(cx).into_iter())
        .map(|entry| match entry.kind {
            ActivityKind::Call { operation, outcome } => (operation, outcome.is_ok()),
            other => panic!("logged {other:?}"),
        })
        .collect();
    let pick = |taken| ("account_pick".to_owned(), taken);
    assert_eq!(logged, [pick(false), pick(false), pick(true)]);
}

#[gpui_kit::test]
fn no_agent_and_no_other_client_picks_the_account_in_use(cx: &mut TestAppContext) {
    let root = repo("control-accounts-agent", &[("README.md", "hi\n")]);
    let _rig = controlled("control-accounts-agent", &[&root], cx);
    let (_accounts, gateway) = two_in_pool(cx);
    for caller in [terminal("term_1"), external("claude")] {
        let refused = taken(&pick(&caller, "bob@example.com", cx)).unwrap().unwrap_err();
        assert_eq!(refused.code, ErrorCode::ScopeDenied);
    }
    assert_eq!(gateway.try_iter().count(), 0, "nothing written");
}
