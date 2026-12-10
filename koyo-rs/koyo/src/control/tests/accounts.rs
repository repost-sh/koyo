//! `claude_accounts_list` as agents read it, through the control pipeline: the pool's accounts,
//! the one in use, when each one's token runs out, and the windows of the reading a chat gave,
//! as of now: one past its reset empty, with no reset.

use gpui_kit::TestAppContext;
use koyo_accounts::pool::{Email, PoolUsage, Window, Write};
use serde_json::{Value, json};

use super::{call, controlled, terminal};
use crate::accounts;
use crate::accounts::tests::pool::{heard, said_back};
use crate::accounts::tests::two_in_pool;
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
        seven_day_overage_included: None,
    };
    let ana = Email::new("ana@example.com").unwrap();
    let elsewhere = said_back(&Write::usage(&ana, Some(&reading)));
    heard(&accounts, Heard::Taken(vec![elsewhere]), cx);
    let listed = call(&terminal("term_1"), "claude_accounts_list", json!({}), cx).unwrap();
    let resets = u64::try_from(resets_at).unwrap() * 1000;
    assert_eq!(
        timeless(listed),
        json!({"accounts": [
            {"email": "ana@example.com", "inUse": true, "windows": [
                { "name": "7 days", "percent": 37.5, "resetsAt": resets, "aheadOfPace": false },
                { "name": "5 hours", "percent": 0.0, "aheadOfPace": false },
            ]},
            {"email": "bob@example.com", "inUse": false, "windows": []},
        ]})
    );
}

#[gpui_kit::test]
fn agents_list_google_accounts_and_note_when_no_quota_reading_yet(cx: &mut TestAppContext) {
    let root = repo("control-google-accounts", &[("README.md", "hi\n")]);
    let _rig = controlled("control-google-accounts", &[&root], cx);
    cx.update(|cx| {
        accounts::providers_status_heard(
            &[koyo_agent::protocol::methods::ProviderStatus {
                provider: "antigravity".into(),
                name: "Google Antigravity".into(),
                state: koyo_agent::protocol::methods::ProviderState::Ready,
                executable: Some("/usr/local/bin/agy".into()),
                version: Some("1.5.19".into()),
                account: Some(koyo_agent::protocol::methods::Account {
                    email: None,
                    plan: Some("Google AI Ultra".into()),
                }),
                message: None,
                auth_method: Some("oauth-personal".into()),
                install_command: None,
                sign_in_command: None,
                chat_view: Some(koyo_agent::protocol::methods::ChatViewStatus {
                    capabilities: koyo_agent::protocol::methods::ProviderCapabilities::all(),
                    instructions: None,
                }),
                cli: None,
            }],
            cx,
        );
    });
    cx.run_until_parked();
    let listed = call(&terminal("term_1"), "google_accounts_list", json!({}), cx).unwrap();
    assert_eq!(listed["trackingEnabled"], json!(true));
    assert_eq!(listed["accounts"][0]["plan"], json!("Google AI Ultra"));
    assert_eq!(listed["accounts"][0]["active"], json!(true));
    assert!(listed["note"].as_str().unwrap().contains("agy --print /usage"));
}
