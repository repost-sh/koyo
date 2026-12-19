//! `koyo app`: reading its arguments, its help from the catalog, and calls against the app's
//! stand-in, printing results and error envelopes as a script reads them.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use koyo_app_api::cli::{self, CLIENT_NAME, Invocation};
use koyo_app_api::rpc::control_folder;
use koyo_app_api::stand_in::{Call, Heard, StandIn};
use koyo_app_api::{ControlError, ErrorCode, RequestId, Scope, catalog};
use koyo_daemon::DaemonDir;
use serde_json::{Value, json};

/// How long a test waits for what the stand-in was asked.
const HEARING: Duration = Duration::from_secs(20);

#[cfg(test)]
fn parse(args: &[&str]) -> Result<Invocation, ControlError> {
    cli::parse(args.iter().map(|arg| (*arg).to_owned()))
}

#[cfg(test)]
fn call(operation: &str, input: Value, request_id: Option<&str>, client: &str) -> Invocation {
    Invocation::Call {
        operation: operation.into(),
        input,
        request_id: request_id.map(|id| RequestId::parse(id).unwrap()),
        client: client.into(),
    }
}

/// Runs `invocation` against the app of the control folder `folder`, answering the exit code
/// and what it printed.
#[cfg(test)]
fn run(invocation: &Invocation, folder: DaemonDir) -> (u8, String) {
    let mut out = Vec::new();
    let code = cli::run(invocation, || Ok(folder), &mut out);
    (code, String::from_utf8(out).unwrap())
}

/// A fresh, empty data folder in the workspace's `target/tmp`.
#[cfg(test)]
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("KOYO_TARGET_DIR"))
        .join("tmp")
        .join(format!("app-cli-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A control folder no app serves.
#[cfg(test)]
fn nowhere() -> DaemonDir {
    control_folder(Path::new("/nowhere"))
}

/// The next call the stand-in was asked, after the session.
#[cfg(test)]
fn next_call(app: &StandIn) -> Call {
    loop {
        match app.next_within(HEARING).unwrap() {
            Heard::Call(call) => return call,
            Heard::Open(_) => {}
            Heard::Follow(read) => panic!("expected a call, heard a follow of {read}"),
        }
    }
}

#[test]
fn help_is_asked_for_in_several_ways() {
    for args in [&[][..], &["help"], &["--help"], &["-h"]] {
        assert_eq!(parse(args).unwrap(), Invocation::Help(None), "{args:?}");
    }
    assert_eq!(
        parse(&["help", "tab_open"]).unwrap(),
        Invocation::Help(Some("tab_open".into()))
    );
    assert_eq!(
        parse(&["tab_open", "--help"]).unwrap(),
        Invocation::Help(Some("tab_open".into()))
    );
    assert!(parse(&["help", "tab_open", "more"]).is_err());
}

#[test]
fn a_call_takes_json_a_request_id_and_a_client_name() {
    assert_eq!(
        parse(&["app_status"]).unwrap(),
        call("app_status", json!({}), None, CLIENT_NAME)
    );
    assert_eq!(
        parse(&[
            "tab_open",
            "--json",
            r#"{"kind":"browser"}"#,
            "--request-id",
            "r-1",
            "--client",
            "ci"
        ])
        .unwrap(),
        call("tab_open", json!({ "kind": "browser" }), Some("r-1"), "ci")
    );
    assert_eq!(
        parse(&[
            "tab_open",
            r#"--json={"kind":"terminal"}"#,
            "--request-id=r-2"
        ])
        .unwrap(),
        call(
            "tab_open",
            json!({ "kind": "terminal" }),
            Some("r-2"),
            CLIENT_NAME
        )
    );
    assert_eq!(
        parse(&["tab_reopen", "--json", r#"{"requestId":"r-3"}"#]).unwrap(),
        call("tab_reopen", json!({}), Some("r-3"), CLIENT_NAME)
    );
}

#[test]
fn malformed_arguments_are_invalid_input() {
    let cases: &[&[&str]] = &[
        &["--json", "{}"],
        &["app_status", "--bogus"],
        &["app_status", "extra"],
        &["app_status", "--json"],
        &["app_status", "--json", "{}", "--json", "{}"],
        &["app_status", "--json", "[1]"],
        &["app_status", "--json", "{nope"],
        &["app_status", "--request-id", "has space"],
        &[
            "tab_reopen",
            "--request-id",
            "a",
            "--json",
            r#"{"requestId":"b"}"#,
        ],
        &["app_status", "--client", " "],
    ];
    for args in cases {
        let error = parse(args).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{args:?}");
    }
}

#[test]
fn help_lists_every_operation_and_shows_one_with_its_schema() {
    let (code, text) = run(&Invocation::Help(None), nowhere());
    assert_eq!(code, 0);
    for descriptor in catalog() {
        let line = text
            .lines()
            .find(|line| line.split_whitespace().next() == Some(descriptor.name))
            .unwrap_or_else(|| panic!("{} isn't listed", descriptor.name));
        assert!(line.contains(descriptor.scope.id()), "{line}");
        assert!(line.contains(descriptor.title), "{line}");
    }
    let (code, text) = run(&Invocation::Help(Some("worktree_delete".into())), nowhere());
    assert_eq!(code, 0);
    assert!(text.contains("Scope: destructive"), "{text}");
    assert!(text.contains("confirms each call"), "{text}");
    assert!(text.contains("\"additionalProperties\": false"), "{text}");
    let (code, text) = run(&Invocation::Help(Some("nope".into())), nowhere());
    assert_eq!(code, 1);
    assert_eq!(envelope(&text)["code"], "invalid_input");
}

#[test]
fn without_an_app_a_call_prints_app_not_running() {
    let folder = control_folder(&scratch("none"));
    let (code, text) = run(&call("app_status", json!({}), None, CLIENT_NAME), folder);
    assert_eq!(code, 1);
    let error = envelope(&text);
    assert_eq!(error["code"], "app_not_running");
    assert_eq!(error["retryable"], true);
}

#[test]
fn an_unknown_operation_fails_before_connecting() {
    let (code, text) = run(&call("app_launch", json!({}), None, CLIENT_NAME), nowhere());
    assert_eq!(code, 1);
    let error = envelope(&text);
    assert_eq!(error["code"], "invalid_input");
    assert!(
        error["message"].as_str().unwrap().contains("relay"),
        "{error}"
    );
}

#[test]
fn a_call_prints_the_apps_output_then_its_error_envelope() {
    let folder = control_folder(&scratch("call"));
    let grant = Scope::DEFAULT_GRANT.to_vec();
    let app = StandIn::start(&folder, grant, Arc::new(|_| Ok(json!({ "projects": [], "spaces": [], "shownSpace": 1 })))).unwrap();
    let (code, text) = run(&call("project_list", json!({}), None, "ci"), folder.clone());
    assert_eq!(code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({ "projects": [], "spaces": [], "shownSpace": 1 })
    );
    let Heard::Open(introduction) = app.next_within(HEARING).unwrap() else {
        panic!("the CLI opened its session first");
    };
    assert_eq!(introduction.client.name, "ci");
    assert!(introduction.cwd.is_some());
    let asked = next_call(&app);
    assert_eq!((asked.operation, asked.request_id), ("project_list", None));
    drop(app);

    let refuse = Arc::new(|_: &Call| Err(ControlError::scope_denied(Scope::Destructive)));
    let app = StandIn::start(&folder, vec![Scope::Read], refuse).unwrap();
    let delete = call(
        "worktree_delete",
        json!({ "worktree": "feat" }),
        Some("del-1"),
        CLIENT_NAME,
    );
    let (code, text) = run(&delete, folder);
    assert_eq!(code, 1);
    let error = envelope(&text);
    assert_eq!(error["code"], "scope_denied");
    assert_eq!(error["details"]["scope"], "destructive");
    assert_eq!(next_call(&app).request_id.as_deref(), Some("del-1"));
}

/// The error of an envelope the CLI printed, which is all it printed.
#[cfg(test)]
fn envelope(text: &str) -> Value {
    let printed: Value = serde_json::from_str(text).unwrap();
    let object = printed.as_object().unwrap();
    assert_eq!(object.len(), 1, "{text}");
    printed["error"].clone()
}
