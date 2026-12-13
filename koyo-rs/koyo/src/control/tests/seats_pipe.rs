//! A window pipe as the window that acts serves it: a host asks for it (`pipe.wanted`), the
//! window checks it serves the same window tools and shows that worktree of the host's, dials
//! the host back and serves app control on the connection, its caller held to the pipe's seat
//! whatever its hello says; or refuses it in words the container's process is told.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui_kit::TestAppContext;
use koyo_app_control::frame::MAX_CLIENT_FRAME;
use koyo_app_control::transport::Connection;
use koyo_app_control::{ClientFrame, Hello, catalog_digest};
use koyo_term_control::CliChat;
use serde_json::{Value, json};

use super::chats::summary;
use super::host::{Heard, member_host};
use super::seats::{OWN, WEB, seated_on};
use super::socket::{answer_next, next_frame};
use super::{hello_of, read_shell, terminal};
use crate::test_support::scratch;
use crate::workspace_service::stand_in::until;

/// What the host tells the window that acts: pipe `pipe` of chat `OWN` in `worktree`, for a
/// process of the catalog `catalog` and the release `release`.
fn wanted(pipe: &str, worktree: &str, (catalog, release): (&str, &str)) -> Value {
    let params = json!({
        "pipe": pipe, "chat": OWN, "worktree": worktree, "catalog": catalog, "release": release,
    });
    json!({ "event": "pipe.wanted", "params": params })
}

/// The refusals the window sent, in order: each one's pipe, code and words.
fn refusals(heard: &Heard) -> Vec<(String, String, String)> {
    (heard.of("pipe.refuse").into_iter())
        .map(|params| {
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            (text(&params["pipe"]), text(&params["error"]["code"]), text(&params["error"]["message"]))
        })
        .collect()
}

/// The connection the window dialed back for a pipe, once it has.
fn dialed_back(heard: &Heard, cx: &mut TestAppContext) -> UnixStream {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        if let Some(stream) = heard.served() {
            return stream;
        }
        assert!(Instant::now() < deadline, "the window didn't dial back");
        std::thread::park_timeout(Duration::from_millis(5));
    }
}

#[gpui_kit::test]
fn a_pipe_is_served_held_to_its_seat_and_refused_when_it_cant_be(cx: &mut TestAppContext) {
    let mut heard = None;
    let mut seated = seated_on(
        "seat-pipe",
        |key| {
            let (member, hearing) = member_host(key, &scratch("seat-pipe-host"));
            heard = Some(hearing);
            member
        },
        cx,
    );
    let heard = heard.unwrap();
    let chats = read_shell(&seated.rig, cx, |shell, _| shell.chat_tabs.of(&seated.member).unwrap().clone());
    chats.update(cx, crate::chat::Chats::connect);
    until(cx, "the server's chats are reached", |cx| {
        chats.read_with(cx, |chats, _| *chats.connection() == crate::chat::Connection::Connected)
    });
    chats.update(cx, |chats, cx| chats.hear_summaries(vec![summary(OWN, Path::new(WEB), "2026-12-13T10:00:00Z")], cx));
    let ours = catalog_digest();
    let release = env!("CARGO_PKG_VERSION");

    heard.tell(&wanted("p-old", WEB, (&"0".repeat(64), "0.0.1")));
    until(cx, "the window refuses it", |_| refusals(&heard).len() == 1);
    let (pipe, code, words) = refusals(&heard).remove(0);
    assert_eq!((pipe.as_str(), code.as_str()), ("p-old", "daemon_version_mismatch"));
    assert_eq!(
        words,
        format!("The server's Koyo 0.0.1 is behind this Mac's {release}, and its window tools differ: update Koyo on the server.")
    );
    heard.tell(&wanted("p-elsewhere", "/var/lib/koyo/work/nowhere", (&ours, release)));
    until(cx, "the window refuses it", |_| refusals(&heard).len() == 2);
    let (pipe, code, words) = refusals(&heard).remove(1);
    assert_eq!(
        (pipe.as_str(), code.as_str(), words.as_str()),
        ("p-elsewhere", "not_found", "Koyo's window doesn't show that worktree.")
    );

    heard.tell(&wanted("p-1", WEB, (&ours, release)));
    let stream = dialed_back(&heard, cx);
    let serve = heard.of("pipe.serve");
    assert_eq!(serve, vec![json!({ "pipe": "p-1" })], "the window served the pipe it was asked for");
    let (mut reader, writer) = Connection::over(stream, Vec::new()).split().unwrap();
    let (_done, mut served) = oneshot::channel::<()>();
    let says_its_here = Hello {
        worktree: Some(seated.mac.display().to_string()),
        cwd: Some(seated.mac.display().to_string()),
        ..hello_of(&terminal("term_1"))
    };
    writer.write(&ClientFrame::Hello(says_its_here), MAX_CLIENT_FRAME).unwrap();
    answer_next(&mut seated.rig, &mut served, cx);
    assert_eq!(next_frame(&mut reader)["type"], json!("welcome"));
    let listed = json!({ "type": "call", "id": 1, "operation": "tab_list", "input": { "all": true } });
    writer.write(&listed, MAX_CLIENT_FRAME).unwrap();
    answer_next(&mut seated.rig, &mut served, cx);
    let answer = next_frame(&mut reader);
    let worktrees: Vec<&Value> = (answer["output"]["worktrees"].as_array().unwrap().iter())
        .map(|worktree| &worktree["path"])
        .collect();
    assert_eq!(worktrees, vec![&json!(WEB)], "{answer}");
    let opened = json!({ "type": "call", "id": 2, "operation": "tab_open", "input": { "kind": "launcher" } });
    writer.write(&opened, MAX_CLIENT_FRAME).unwrap();
    answer_next(&mut seated.rig, &mut served, cx);
    assert_eq!(next_frame(&mut reader)["output"]["worktree"], json!(WEB), "its default is its seat");
}

#[gpui_kit::test]
fn a_cli_chats_pane_tells_its_host_it_shows_and_that_it_shows_no_more(cx: &mut TestAppContext) {
    let mut heard = None;
    let seated = seated_on(
        "seat-cli",
        |key| {
            let (member, hearing) = member_host(key, &scratch("seat-cli-host"));
            heard = Some(hearing);
            member
        },
        cx,
    );
    let heard = heard.unwrap();
    let chat = |id: &str| CliChat {
        provider: "claude".into(),
        id: id.into(),
    };
    let (opened, back) = ("0193a2f0-6c1e-7b3a-9f21-0000000c1101", "0193a2f0-6c1e-7b3a-9f21-0000000c1102");
    let pane = seated.rig.shell.update(cx, |shell, cx| {
        shell.chat_tabs.bring_back_cli(seated.member, back);
        let terminal = shell.terminals.add_chat();
        shell.workspace.add_cli_chat_tab(&seated.seat, chat(back), terminal, false);
        let terminal = shell.terminals.add_chat();
        let pane = shell.workspace.add_cli_chat_tab(&seated.seat, chat(opened), terminal, false);
        shell.chat_tabs.retain(&shell.workspace, cx);
        pane.unwrap()
    });
    until(cx, "the host hears both show", |_| heard.of("cli.open").len() == 2);
    let mut told = heard.of("cli.open");
    told.sort_by_key(|params| params["chat"].as_str().map(str::to_owned));
    assert_eq!(
        told,
        vec![json!({ "chat": opened, "resume": false }), json!({ "chat": back, "resume": true })],
        "a pane brought back is no act on its chat"
    );
    let closed = super::call(&terminal("term_1"), "tab_close", json!({ "pane": pane }), cx);
    closed.unwrap();
    until(cx, "the host hears it shows no more", |_| heard.of("cli.close").len() == 1);
    assert_eq!(heard.of("cli.close"), vec![json!({ "chat": opened })]);
}

