//! `claude_accounts_list` as agents read it, through the control pipeline: an account kept on a
//! sandbox (the fake security, a sandboxed `~/.claude.json`, a queued usage answer), its week,
//! and what keeps a reading from being taken as a stable kind with its remedy.

use gpui_kit::TestAppContext;
use koyo_accounts::http::Response;
use serde_json::{Value, json};

use super::{call, controlled, terminal};
use crate::accounts::tests::{USAGE, kept};
use crate::accounts::{self, TestEnv};
use crate::test_support::repo;

/// `answer` without its accounts' `readAt`, which is when the test ran.
fn timeless(mut answer: Value) -> Value {
    for account in answer["accounts"].as_array_mut().into_iter().flatten() {
        let read = account
            .as_object_mut()
            .and_then(|account| account.remove("readAt"));
        assert!(read.is_none_or(|read| read.is_u64()));
    }
    answer
}

#[gpui_kit::test]
fn agents_list_the_macs_login_with_its_week(cx: &mut TestAppContext) {
    let sandbox = kept();
    let resets_at = chrono::Utc::now().timestamp() + 86_400;
    let stamp = chrono::DateTime::from_timestamp(resets_at, 0)
        .unwrap()
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    sandbox.http.queue_json(
        USAGE,
        200,
        &json!({"seven_day": {"utilization": 41.0, "resets_at": stamp}}),
    );
    let env = sandbox.env();
    cx.update(|cx| cx.set_global(TestEnv(env)));
    let root = repo("control-accounts", &[("README.md", "hi\n")]);
    let _rig = controlled("control-accounts", &[&root], cx);
    cx.update(accounts::window_activated);
    cx.run_until_parked();
    let listed = call(&terminal("term_1"), "claude_accounts_list", json!({}), cx).unwrap();
    let resets = u64::try_from(resets_at).unwrap() * 1000;
    assert_eq!(
        timeless(listed),
        json!({"managed": true, "accounts": [{
            "email": "ana@example.com", "organisation": "Acme", "active": true,
            "windows": [{ "name": "7 days", "percent": 41.0, "resetsAt": resets, "aheadOfPace": false }],
        }]})
    );
}

#[gpui_kit::test]
fn a_rate_limit_is_listed_as_its_kind_with_when_it_ends(cx: &mut TestAppContext) {
    let sandbox = kept();
    let limited = Response {
        status: 429,
        headers: vec![("retry-after".into(), "120".into())],
        body: b"{}".to_vec(),
    };
    sandbox.http.queue(USAGE, Ok(limited));
    let env = sandbox.env();
    cx.update(|cx| cx.set_global(TestEnv(env)));
    let root = repo("control-accounts-limited", &[("README.md", "hi\n")]);
    let _rig = controlled("control-accounts-limited", &[&root], cx);
    cx.update(accounts::window_activated);
    cx.run_until_parked();
    let listed = call(&terminal("term_1"), "claude_accounts_list", json!({}), cx).unwrap();
    let problem = &listed["accounts"][0]["problem"];
    assert_eq!(problem["kind"], json!("rate_limited"));
    assert!(
        problem["message"]
            .as_str()
            .unwrap()
            .starts_with("Rate-limited until ")
    );
    assert!(problem["until"].is_u64());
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
