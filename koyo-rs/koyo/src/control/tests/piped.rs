//! A chat on another host, served on its window pipe as a chat here is: its worktree on its host
//! is its own, so what a call does in the caller's worktree by default lands there, and it sees
//! and drives the whole window, Koyo's browser pages included, under the same switch, scopes and
//! confirmations. The host asks the window for the pipe (`pipe.wanted`), the window dials it
//! back and serves it, and the chat's hello there is welcomed as soon as the window knows the
//! chat, a chat it has just made included.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui_kit::TestAppContext;
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::pipes::PipeParams;
use koyo_app_control::frame::MAX_CLIENT_FRAME;
use koyo_app_control::transport::Connection;
use koyo_app_control::{ClientFrame, ClientInfo, ControlError, ErrorCode, Hello};
use koyo_gateway_control::DeviceId;
use koyo_term_control::Status;
use koyo_workspace_control::{ContainerState, Head, Listing, Worktree};
use serde_json::{Value, json};

use super::chats::summary;
use super::host::{Heard, member_host};
use super::socket::{answer_next, next_frame};
use super::{Caller, Request, Rig, call, connected, controlled, handle, read_shell, slot, taken, terminal};
use crate::chat::{Chats, Connection as Reached};
use crate::control::caller::Piped;
use crate::hosts;
use crate::place::{HostId, Seat};
use crate::projects::WorktreeRead;
use crate::test_support::{repo, scratch, select, terminal_record};
use crate::workspace_service::stand_in::{checkout, main_checkout, until};

/// The server's project, and the worktree of its container the chat runs in.
const PROJECT: &str = "/var/lib/koyo/projects/web";
const WEB: &str = "/var/lib/koyo/work/web";
/// The chat on the server.
const OWN: &str = "0193a2f0-6c1e-7b3a-9f21-00000000ce11";

/// A window with a project of this Mac's at `mac`, selected, and the server `member`'s project,
/// whose worktree `WEB` is a Cloud container's, where the chat `OWN` runs; its agent host a
/// stand-in that hears what it's asked.
struct OnAServer {
    rig: Rig,
    mac: PathBuf,
    seat: Seat,
    heard: Heard,
}

fn on_a_server(name: &str, cx: &mut TestAppContext) -> OnAServer {
    let mac = repo(&format!("{name}-mac"), &[("README.md", "hi\n")]);
    let rig = controlled(name, &[&mac], cx);
    let key = DeviceId::from_bytes([7; 32]);
    let member = HostId::Member(key);
    let (server, heard) = member_host(key, &scratch(&format!("{name}-host")));
    cx.update(|cx| hosts::set_members(cx, vec![server]));
    let project = Seat {
        host: member,
        path: PROJECT.into(),
    };
    let web = Worktree {
        container: Some(ContainerState::Running),
        ..checkout(Path::new(WEB), Head::Branch("koyo/web".into()), false)
    };
    rig.shell.update(cx, |shell, cx| {
        shell.workspace.hold_project(&project.stand_in_key(), "web".into(), project.clone());
        let listing = Listing {
            worktrees: vec![main_checkout(&project.path), web],
            user: None,
        };
        let read = WorktreeRead::of(WorktreeRead::number(), Ok(listing));
        shell.show_worktrees_on(&project, read, cx);
        cx.notify();
    });
    cx.run_until_parked();
    select(&rig.shell, &mac, cx);
    let chats = read_shell(&rig, cx, |shell, _| shell.chat_tabs.of(&member).unwrap().clone());
    chats.update(cx, Chats::connect);
    until(cx, "the server's chats are reached", |cx| {
        chats.read_with(cx, |chats, _| *chats.connection() == Reached::Connected)
    });
    let own = summary(OWN, Path::new(WEB), "2026-12-13T10:00:00Z");
    chats.update(cx, |chats, cx| chats.hear_summaries(vec![own], cx));
    let seat = Seat {
        host: member,
        path: WEB.into(),
    };
    OnAServer {
        rig,
        mac,
        seat,
        heard,
    }
}

/// The hello of `koyo mcp` in a container, which says nothing the app reads of where it runs.
fn container_hello() -> Hello {
    Hello {
        chat: Some("not-its-chat".into()),
        cwd: Some("/".into()),
        worktree: Some("/".into()),
        ..Hello::new(ClientInfo {
            name: "koyo mcp".into(),
            version: "test".into(),
        })
    }
}

/// The caller the app welcomes on a window pipe of chat `chat` in `seat`, as the pipe's hello is
/// answered.
fn piped(seat: &Seat, chat: &str, cx: &mut TestAppContext) -> Result<Caller, ControlError> {
    let (answered, reply) = slot();
    let piped = Piped {
        seat: seat.clone(),
        chat: PipeParams::Chat(ThreadId(chat.into())),
    };
    let hello = container_hello();
    cx.update(|cx| handle(Request::Hello { hello, piped: Some(piped), reply }, cx));
    cx.run_until_parked();
    let welcome = taken(&answered).expect("the hello is answered")?;
    Ok(connected(welcome.caller))
}

/// The worktree pane `pane` is in, and its host.
fn where_is(rig: &Rig, pane: &Value, cx: &TestAppContext) -> Option<Seat> {
    let pane = pane.as_u64()?;
    read_shell(rig, cx, |shell, _| {
        let ((project, branch, _), _) = shell.workspace.find_pane(|found| found.id == pane)?;
        Some(shell.workspace.projects[project].branches[branch].seat())
    })
}

#[gpui_kit::test]
fn a_chat_on_a_server_opens_in_its_worktree_there_and_sees_the_window_as_a_chat_here(
    cx: &mut TestAppContext,
) {
    let server = on_a_server("piped-served", cx);
    let caller = piped(&server.seat, OWN, cx).unwrap();
    assert_eq!(caller.chat.as_deref(), Some(OWN), "the pipe's chat, not what its hello says");

    let opened = call(&caller, "tab_open", json!({ "kind": "terminal" }), cx).unwrap();
    assert_eq!(opened["worktree"], json!(WEB), "not the worktree the window shows");
    assert_eq!(where_is(&server.rig, &opened["pane"], cx), Some(server.seat.clone()));

    let browser = json!({ "kind": "browser", "url": "https://example.com/" });
    let opened = call(&caller, "tab_open", browser, cx).unwrap();
    let pane = opened["pane"].clone();
    assert_eq!(where_is(&server.rig, &pane, cx), Some(server.seat.clone()));
    let pages = call(&caller, "browser_list", json!({}), cx).unwrap();
    assert_eq!(pages["pages"][0]["pane"], pane);
    assert_eq!(pages["pages"][0]["worktree"], json!(WEB));
    let read = call(&caller, "browser_read", json!({ "pane": pane }), cx).unwrap_err();
    assert_eq!(read.code, ErrorCode::BrowserUnavailable, "found and asked of the engine, which tests never start");

    let all = json!({ "all": true });
    let seen = call(&caller, "tab_list", all.clone(), cx).unwrap();
    assert_eq!(seen, call(&terminal("term_1"), "tab_list", all, cx).unwrap());
    let worktrees: Vec<&Value> = (seen["worktrees"].as_array().unwrap().iter())
        .map(|worktree| &worktree["path"])
        .collect();
    assert!(worktrees.contains(&&json!(server.mac)) && worktrees.contains(&&json!(WEB)), "{seen}");

    let chats = call(&caller, "chat_list", json!({}), cx).unwrap();
    assert_eq!(chats["chats"][0]["id"], json!(OWN), "its worktree's chats, on its host");
    let shown = call(&caller, "chat_open", json!({ "chat": OWN }), cx).unwrap();
    assert_eq!(shown["worktree"], json!(WEB));
}

/// A terminal named by its handle is one of the caller's host's, wherever the tab opens: an agent
/// of this Mac's reveals this Mac's terminal though the window shows the server's worktree.
#[gpui_kit::test]
fn a_terminal_named_by_its_handle_is_the_callers_hosts(cx: &mut TestAppContext) {
    let server = on_a_server("piped-reveal", cx);
    let mac = server.mac.display().to_string();
    let record = terminal_record("term_mac", &mac, Status::Idle, "");
    server.rig.shell.update(cx, |shell, cx| {
        shell.terminal_heard(&record, cx);
        let (project, branch) = shell.workspace.unit_at(&server.seat).unwrap();
        shell.workspace.select_branch(project, branch);
    });
    let asked = json!({ "kind": "terminal", "terminal": "term_mac" });
    let opened = call(&terminal("term_1"), "tab_open", asked, cx).unwrap();
    let here = Seat::here(&server.mac);
    assert_eq!(where_is(&server.rig, &opened["pane"], cx), Some(here));
}

#[gpui_kit::test]
fn with_koyo_tools_off_a_chat_on_a_server_is_refused_as_a_chat_here_is(cx: &mut TestAppContext) {
    let server = on_a_server("piped-off", cx);
    let caller = piped(&server.seat, OWN, cx).unwrap();
    cx.update(|cx| crate::settings::update(cx, |settings| settings.koyo_tools = false));
    let refused = call(&caller, "tab_list", json!({}), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::ControlDisabled);
    let again = piped(&server.seat, OWN, cx).unwrap_err();
    assert_eq!(again.code, ErrorCode::ControlDisabled);
}

/// The connection the window dialed back for a pipe, once it has.
fn dialed_back(heard: &Heard, cx: &mut TestAppContext) -> Connection {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
        if let Some(stream) = heard.served() {
            return Connection::over(stream, Vec::new());
        }
        assert!(Instant::now() < deadline, "the window didn't dial back");
        std::thread::park_timeout(Duration::from_millis(5));
    }
}

/// Has the host ask the window for pipe `pipe` of chat `chat` in `WEB`, says the chat's hello on
/// the connection the window dials back, which is welcomed, and calls `operation` with `input`
/// there: what the call is answered.
fn through_a_pipe(
    server: &mut OnAServer,
    (pipe, chat): (&str, &str),
    (operation, input): (&str, Value),
    cx: &mut TestAppContext,
) -> Value {
    let params = json!({ "pipe": pipe, "chat": chat, "worktree": WEB });
    server.heard.tell(&json!({ "event": "pipe.wanted", "params": params }));
    let (mut reader, writer) = dialed_back(&server.heard, cx).split().unwrap();
    let (_done, mut ended) = oneshot::channel::<()>();
    writer.write(&ClientFrame::Hello(container_hello()), MAX_CLIENT_FRAME).unwrap();
    answer_next(&mut server.rig, &mut ended, cx);
    let welcome = next_frame(&mut reader);
    assert_eq!(welcome["type"], json!("welcome"), "{welcome}");
    let asked = json!({ "type": "call", "id": 1, "operation": operation, "input": input });
    writer.write(&asked, MAX_CLIENT_FRAME).unwrap();
    answer_next(&mut server.rig, &mut ended, cx);
    next_frame(&mut reader)
}

#[gpui_kit::test]
fn a_pipe_the_host_asks_for_is_dialed_back_and_its_chat_served_a_new_one_at_once(
    cx: &mut TestAppContext,
) {
    let mut server = on_a_server("piped-dialed", cx);
    let terminal = ("tab_open", json!({ "kind": "terminal" }));
    let opened = through_a_pipe(&mut server, ("p-1", OWN), terminal, cx);
    assert_eq!(server.heard.of("pipe.serve"), vec![json!({ "pipe": "p-1" })]);
    assert_eq!(opened["output"]["worktree"], json!(WEB), "{opened}");

    let caller = piped(&server.seat, OWN, cx).unwrap();
    let made = super::host::until_answered(
        &super::send(&caller, None, super::op("chat_create", json!({ "text": "Go." })), cx),
        cx,
    )
    .unwrap();
    let new = made["chat"].as_str().unwrap().to_owned();
    let listed = ("tab_list", json!({}));
    let listed = through_a_pipe(&mut server, ("p-2", &new), listed, cx);
    assert_eq!(listed["type"], json!("result"), "{listed}");
}
