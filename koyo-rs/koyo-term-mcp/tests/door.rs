//! `koyo mcp --in-container` end to end against a stand-in door: a real MCP client lists and
//! calls the tools of a server whose terminals and app are reached only through a container's
//! door, as `Door::reaches` makes it. Each leg is a pipe naming the server's chat; the window's
//! goes to a fake Koyo, the terminals' to a fake daemon. What the server lists is what a chat on
//! a server is served, and the door's refusals reach the agent as they were said.

#![cfg(unix)]

#[cfg(test)]
pub mod common;

use std::path::Path;
use std::sync::Arc;

use common::door::{FakeTerminals, Kind, StandInDoor, Window};
use common::{FakeApp, Heard, call, connect, failure, legacy, scratch};
use koyo_agent_wire::protocol::ids::ThreadId;
use koyo_agent_wire::protocol::pipes::PipeParams;
use koyo_app_control::{ControlError, ErrorCode as AppCode, Reach as AppReach, Topic, catalog};
use koyo_term_control::catalog::{CATALOG, Scope};
use koyo_term_mcp::{Config, Door, Server};
use rmcp::ServiceError;
use rmcp::model::{CallToolRequestParams, ErrorCode, ProtocolVersion};
use serde_json::{Value, json};

const CHAT: &str = "019b2a3c-0000-7000-8000-000000000001";
const RELEASE: &str = "7.3.1";

/// The server a chat in a container starts, through the door at `path`.
fn contained(path: &Path) -> Server {
    let chat = PipeParams::Chat(ThreadId(CHAT.to_owned()));
    let (daemon, app) = Door::new(path.to_owned(), chat, RELEASE).reaches();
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
    let kind = Kind::Container {
        window,
        terminals: terminals.path().to_owned(),
    };
    (StandInDoor::start(&dir.join("door.sock"), kind), terminals)
}

fn acting(dir: &Path) -> Window {
    Window::Acting(common::endpoint(dir))
}

/// A refusal as the agent host says it.
fn refusal(code: &str, message: &str, retryable: bool) -> Window {
    Window::Refused(json!({ "code": code, "message": message, "retryable": retryable }))
}

#[tokio::test(flavor = "multi_thread")]
async fn through_a_door_it_lists_the_terminals_and_the_window_and_nothing_of_this_mac() {
    let dir = scratch("door-list");
    let (door, _terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    let tools = session.peer().list_all_tools().await.unwrap();
    let listed = |name: &str| tools.iter().any(|tool| tool.name == name);

    for operation in CATALOG.iter().filter(|op| Scope::AGENT.contains(&op.scope)) {
        assert!(listed(operation.name), "{} listed", operation.name);
    }
    for descriptor in catalog() {
        let window = descriptor.reach == AppReach::Window;
        assert_eq!(listed(descriptor.name), window, "{}", descriptor.name);
    }
    for tool in &tools {
        let name = tool.name.as_ref();
        assert!(!name.starts_with("device_") && !name.starts_with("desktop_"), "{name}");
        assert!(!name.starts_with("browser_") && !name.starts_with("file_"), "{name}");
        assert!(!["changes_open", "app_launch", "app_focus"].contains(&name), "{name}");
    }
    let instructions = (session.peer().peer_info())
        .and_then(|info| info.instructions.clone())
        .unwrap();
    assert!(instructions.contains("container"), "{instructions}");
    assert!(door.asked_nothing(), "listing opens no pipe");
}

#[tokio::test(flavor = "multi_thread")]
async fn each_leg_is_a_pipe_of_its_chat_through_the_door() {
    let dir = scratch("door-legs");
    let endpoint = common::endpoint(&dir);
    let app = FakeApp::start(&endpoint, Arc::new(|_| Ok(json!({ "tabs": [] }))));
    let (door, terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;

    let listed = call(&session, "tab_list", json!({})).await;
    assert_ne!(listed.is_error, Some(true), "{listed:?}");
    let asked = door.next();
    assert_eq!(asked["method"], "pipe.window");
    assert_eq!(asked["params"]["chat"], CHAT);
    assert_eq!(asked["params"]["catalog"], koyo_app_control::catalog_digest());
    assert_eq!(asked["params"]["release"], RELEASE);
    let Heard::Hello(hello) = app.next() else {
        panic!("the app is said hello first");
    };
    assert_eq!(hello.chat, None, "the app makes its caller from the pipe, not the hello");
    assert_eq!(app.next_call().operation, "tab_list");

    let terminal = call(&session, "terminal_list", json!({})).await;
    assert_ne!(terminal.is_error, Some(true), "{terminal:?}");
    let asked = door.next();
    assert_eq!(asked["method"], "pipe.terminals");
    assert_eq!(asked["params"], json!({ "chat": CHAT }));
    assert_eq!(terminals.next_hello().client.version, RELEASE);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_it_doesnt_list_is_an_unknown_tool_and_reaches_nothing() {
    let dir = scratch("door-unlisted");
    let (door, terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    for name in ["device_list", "desktop_open", "browser_navigate", "file_open", "app_launch"] {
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
    let endpoint = common::endpoint(&dir);
    let words = "That needs this Mac: a chat on a server can't use its simulators or agent desktop, or bring Koyo forward.";
    let _app = FakeApp::start(
        &endpoint,
        Arc::new(move |_| Err(ControlError::new(AppCode::Unsupported, words))),
    );
    let (door, _terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    let opened = call(&session, "tab_open", json!({ "kind": "desktop" })).await;
    let refused = failure(&opened);
    assert_eq!(refused["code"], "unsupported");
    assert_eq!(refused["message"], words);
    assert_eq!(refused["retryable"], false);

    let dir = scratch("door-behind");
    let behind = "The server's Koyo 7.3.1 is behind this Mac's 7.4.0: update the server.";
    let (door, _terminals) = stand_in(&dir, refusal("daemon_version_mismatch", behind, false));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    let refused = failure(&call(&session, "tab_list", json!({})).await);
    assert_eq!(refused["code"], "daemon_version_mismatch");
    assert_eq!(refused["message"], behind);
    assert_eq!(refused["retryable"], false);

    let dir = scratch("door-unknown");
    let unknown = "Koyo doesn't know that chat in that worktree yet.";
    let (door, _terminals) = stand_in(&dir, refusal("not_found", unknown, true));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    let refused = failure(&call(&session, "tab_list", json!({})).await);
    assert_eq!(refused["code"], "not_found");
    assert_eq!(refused["retryable"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_window_acting_the_agent_is_told_so_and_the_terminals_still_work() {
    let dir = scratch("door-none");
    let none = "No Mac with this chat open is connected to this server: Koyo's window tools act in a window that shows the chat. Its terminal tools work without one.";
    let (door, terminals) = stand_in(&dir, refusal("app_not_running", none, true));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    let refused = failure(&call(&session, "tab_list", json!({})).await);
    assert_eq!(refused["code"], "app_not_running");
    assert_eq!(refused["message"], none);
    assert_eq!(refused["retryable"], true);
    assert_eq!(door.next()["method"], "pipe.window");

    let listed = call(&session, "terminal_list", json!({})).await;
    assert_ne!(listed.is_error, Some(true), "{listed:?}");
    assert_eq!(door.next()["method"], "pipe.terminals");
    terminals.next_hello();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_window_pipe_ending_mid_session_is_lost_and_the_next_call_connects_again() {
    let dir = scratch("door-ended");
    let endpoint = common::endpoint(&dir);
    let (release, held) = crossbeam_channel::unbounded::<()>();
    let (entered, waits) = crossbeam_channel::unbounded::<()>();
    let app = FakeApp::start(
        &endpoint,
        Arc::new(move |call| {
            if call.operation == "chat_read" {
                let _ = entered.send(());
                let _ = held.recv_timeout(common::HEARING);
            }
            Ok(json!({}))
        }),
    );
    let (door, _terminals) = stand_in(&dir, acting(&dir));
    let (session, _) = connect(contained(door.path()), ProtocolVersion::V_2025_11_25).await;
    legacy(&session, "koyo://tabs", true).await;
    assert_eq!(app.next_subscribe(), [Topic::Workspace]);
    assert_eq!(door.next()["method"], "pipe.window");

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
    assert_eq!(lost, serde_json::to_value(ControlError::connection_lost()).unwrap());
    assert_eq!(lost["retryable"], true);
    drop(release);
    assert_eq!(app.next_call().operation, "chat_read");

    assert_eq!(door.next()["method"], "pipe.window", "the topics are followed again");
    assert_eq!(app.next_subscribe(), [Topic::Workspace]);
    let listed = call(&session, "tab_list", json!({})).await;
    assert_ne!(listed.is_error, Some(true), "{listed:?}");
    assert_eq!(app.next_call().operation, "tab_list");
}

#[tokio::test(flavor = "multi_thread")]
async fn in_container_where_no_door_answers_its_pipes_it_gets_nothing() {
    let dir = scratch("door-nothing");
    let (session, _) =
        connect(contained(&dir.join("door.sock")), ProtocolVersion::V_2025_11_25).await;
    for name in ["tab_list", "terminal_list"] {
        let refused = failure(&call(&session, name, json!({})).await);
        assert_eq!(refused["code"], "internal", "{name}: {refused}");
        assert_eq!(refused["retryable"], true, "{name}");
    }

    let dir = scratch("door-own");
    let endpoint = common::endpoint(&dir);
    let app = FakeApp::start(&endpoint, Arc::new(|_| Ok(json!({}))));
    let own = StandInDoor::start(&dir.join("door.sock"), Kind::Own);
    let (session, _) = connect(contained(own.path()), ProtocolVersion::V_2025_11_25).await;
    for name in ["tab_list", "terminal_list"] {
        let refused: Value = failure(&call(&session, name, json!({})).await);
        assert!(
            refused["message"].as_str().unwrap().contains("never on the host's own"),
            "{name}: {refused}"
        );
        own.next();
    }
    drop(app);
}
