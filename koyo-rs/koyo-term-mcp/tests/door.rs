//! `koyo mcp --in-container` end to end against a stand-in door: a real MCP client lists and
//! calls the tools of a server whose terminals and app are reached only through a container's
//! door, as `Door::reaches` makes it. Each leg calls through the door, the app's naming the
//! server's chat; the app's calls go to the app's stand-in, the terminals' to a fake daemon. What
//! the server lists is what a chat on a server is served, and the door's refusals reach the agent
//! as they were said.

#![cfg(unix)]

#[cfg(test)]
pub mod common;

use std::path::Path;
use std::sync::Arc;

use common::door::{FakeTerminals, StandInDoor, Window};
use common::{App, answering, answers, call, connect, failure, legacy, scratch};
use koyo_app_api::stand_in::Heard;
use koyo_app_api::{APP_LAUNCH, CallError, ControlError, ErrorCode as AppCode, catalog};
use koyo_term_control::catalog::{CATALOG, Scope};
use koyo_rpc::DoorChat;
use koyo_term_mcp::{Config, Door, Server};
use rmcp::ServiceError;
use rmcp::model::{CallToolRequestParams, ErrorCode, ProtocolVersion};
use serde_json::json;

const CHAT: &str = "019b2a3c-0000-7000-8000-000000000001";
const RELEASE: &str = "7.3.1";

/// The server a chat in a container starts, through the door at `path`.
fn contained(path: &Path) -> Server {
    let chat = DoorChat::Chat(CHAT.to_owned());
    let (daemon, app) = Door::new(path.to_owned(), chat).reaches();
    let config = Config {
        daemon,
        grants: Scope::AGENT.to_vec(),
        cwd: None,
        session: None,
        client: None,
        release: RELEASE,
    };
    Server::new(config, Some(app))
}

/// A door to the fake app and terminals in `dir`, whose window is as `window` says.
fn stand_in(dir: &Path, window: Window) -> (StandInDoor, FakeTerminals) {
    let terminals = FakeTerminals::start(&dir.join("term.sock"));
    let door = StandInDoor::start(&dir.join("door.sock"), window, terminals.path());
    (door, terminals)
}

fn acting(dir: &Path) -> Window {
    Window::Acting(common::folder(dir))
}

/// The chat the server's app calls name, as the door reads it.
fn named() -> String {
    format!("chat {CHAT}")
}

#[tokio::test(flavor = "multi_thread")]
async fn through_a_door_it_lists_what_a_chat_here_is_listed_but_the_simulators_and_agent_desktop() {
    let dir = scratch("door-list");
    let (door, _terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    let tools = session.peer().list_all_tools().await.unwrap();
    let listed = |name: &str| tools.iter().any(|tool| tool.name == name);

    for operation in CATALOG.iter().filter(|op| Scope::AGENT.contains(&op.scope)) {
        assert!(listed(operation.name), "{} listed", operation.name);
    }
    for descriptor in catalog() {
        let name = descriptor.name;
        let here = !name.starts_with("device_") && !name.starts_with("desktop_");
        assert_eq!(listed(name), here, "{name}");
    }
    assert!(!listed(APP_LAUNCH));
    let instructions = (session.peer().peer_info())
        .and_then(|info| info.instructions.clone())
        .unwrap();
    assert!(instructions.contains("container"), "{instructions}");
    assert!(door.asked_nothing(), "listing calls nothing through the door");
}

#[tokio::test(flavor = "multi_thread")]
async fn each_leg_calls_through_the_door_the_apps_calls_naming_its_chat() {
    let dir = scratch("door-legs");
    let app = App::start(&common::folder(&dir), answering());
    let (door, terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;

    let listed = call(&session, "tab_list", json!({})).await;
    assert_ne!(listed.is_error, Some(true), "{listed:?}");
    let opened = door.next();
    assert_eq!(opened.path, "/koyo.app.v1.AppService/OpenSession");
    assert_eq!(opened.chat, Some(named()));
    assert_eq!(door.next_at("/koyo.app.v1.").chat, Some(named()));
    let Heard::Open(introduction) = app.next() else {
        panic!("the session opens first");
    };
    assert_eq!(
        introduction.chat, None,
        "the app makes its caller from the chat the call names, not the introduction"
    );
    let listing = app.next_call();
    assert_eq!(listing.operation, "tab_list");
    assert_eq!(listing.chat, Some(DoorChat::Chat(CHAT.to_owned())));

    let terminal = call(&session, "terminal_list", json!({})).await;
    assert_ne!(terminal.is_error, Some(true), "{terminal:?}");
    assert!(door.next_at("/koyo.term.v1.").path.starts_with("/koyo.term.v1.TerminalService/"));
    assert_eq!(terminals.next_hello().release, RELEASE);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_it_doesnt_list_is_an_unknown_tool_and_reaches_nothing() {
    let dir = scratch("door-unlisted");
    let (door, terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    for name in ["device_list", "desktop_open", "app_launch"] {
        let request = CallToolRequestParams::new(name).with_arguments(serde_json::Map::new());
        let refused = session.peer().call_tool(request).await.unwrap_err();
        let ServiceError::McpError(error) = refused else {
            panic!("{name}: {refused}");
        };
        assert_eq!(error.code, ErrorCode::INVALID_PARAMS, "{name}");
        assert_eq!(error.message, format!("Unknown tool: {name}"));
    }
    assert!(door.asked_nothing());
    assert!(terminals.heard_nothing());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_comes_back_with_its_code_its_words_and_whether_its_retryable() {
    let dir = scratch("door-refused");
    let words = "Koyo couldn't reach its terminal daemon to open a terminal.";
    let _app = App::start(
        &common::folder(&dir),
        Arc::new(move |_| Err(ControlError::new(AppCode::Unsupported, words))),
    );
    let (door, _terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    let opened = call(&session, "tab_open", json!({ "kind": "terminal" })).await;
    let refused = failure(&opened);
    assert_eq!(refused["code"], "unsupported");
    assert_eq!(refused["message"], words);
    assert_eq!(refused["retryable"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_window_acting_the_agent_is_told_so_and_the_terminals_still_work() {
    let dir = scratch("door-none");
    let none = "No Mac with this chat open is connected to this server: Koyo's window tools act in a window that shows the chat. Its terminal tools work without one.";
    let (door, terminals) = stand_in(&dir, Window::None(none.to_owned()));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    let refused = failure(&call(&session, "tab_list", json!({})).await);
    assert_eq!(refused["code"], "app_not_running");
    assert_eq!(refused["message"], none);
    assert_eq!(refused["retryable"], true);
    assert_eq!(door.next_at("/koyo.app.v1.").chat, Some(named()));

    let listed = call(&session, "terminal_list", json!({})).await;
    assert_ne!(listed.is_error, Some(true), "{listed:?}");
    door.next_at("/koyo.term.v1.");
    terminals.next_hello();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_doors_connection_ending_mid_session_is_lost_and_the_next_call_connects_again() {
    let dir = scratch("door-ended");
    let (release, held) = crossbeam_channel::unbounded::<()>();
    let (entered, waits) = crossbeam_channel::unbounded::<()>();
    let app = App::start(
        &common::folder(&dir),
        Arc::new(move |call| {
            if call.operation == "chat_read" {
                let _ = entered.send(());
                let _ = held.recv_timeout(common::HEARING);
            }
            Ok(answers(call))
        }),
    );
    let (door, _terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    legacy(&session, "koyo://tabs", true).await;
    assert_eq!(app.next_follow(), "tab_list");
    assert_eq!(door.next_at("/koyo.app.v1.").chat, Some(named()));

    let waiting = {
        let peer = session.peer().clone();
        tokio::spawn(async move {
            let arguments = json!({ "chat": "c-1" }).as_object().cloned().unwrap();
            let request = CallToolRequestParams::new("chat_read").with_arguments(arguments);
            peer.call_tool(request).await.unwrap()
        })
    };
    waits.recv_timeout(common::HEARING).unwrap();
    door.end_windows();
    let lost = waiting.await.unwrap();
    let lost = failure(&lost);
    assert_eq!(
        lost,
        CallError::connection_lost().value()
    );
    assert_eq!(lost["retryable"], true);
    drop(release);
    assert_eq!(app.next_call().operation, "chat_read");

    let again = door.next_at("/koyo.app.v1.AppService/OpenSession");
    assert_eq!(again.chat, Some(named()), "the resources are followed again");
    assert_eq!(app.next_follow(), "tab_list");
    let listed = call(&session, "tab_list", json!({})).await;
    assert_ne!(listed.is_error, Some(true), "{listed:?}");
    assert_eq!(app.next_call().operation, "tab_list");
}

#[tokio::test(flavor = "multi_thread")]
async fn in_container_where_no_door_answers_it_gets_nothing() {
    let dir = scratch("door-nothing");
    let (session, _) = connect(
        contained(&dir.join("door.sock")),
        ProtocolVersion::V_2025_11_25,
    )
    .await;
    for name in ["tab_list", "terminal_list"] {
        let refused = failure(&call(&session, name, json!({})).await);
        assert_eq!(refused["code"], "internal", "{name}: {refused}");
        assert_eq!(refused["retryable"], true, "{name}");
    }
}
