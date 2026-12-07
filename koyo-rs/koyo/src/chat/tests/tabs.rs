//! Which chats have tabs, as the host says, whichever client changed it (`settle.rs`): a chat
//! closed or opened on another device closes or opens here, and this client's own requests
//! aren't undone by word of the host that was on its way before their answers.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::mpsc;

use gpui_kit::TestAppContext;
use koyo_agent::protocol::ids::ThreadId;
use serde_json::json;

use super::stand_in::{Reply, StandIn, told, until};
use super::{chats_of, snapshot, summary, tabs, tell};
use crate::chat::chosen::Settings;
use crate::model::PaneKind;
use crate::place::{HostId, WorktreeId};
use crate::test_support::{draw, repo, select, shell_with};

#[gpui_kit::test]
fn a_chat_closed_on_another_device_closes_here_and_one_opened_there_opens_here(
    cx: &mut TestAppContext,
) {
    let root = repo("tabs-elsewhere", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let chats = chats_of(&shell, cx);
    chats.update(cx, |chats, cx| {
        chats.listed(Ok(vec![summary("0001", &root, "Kept", true)]), cx);
    });
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["Kept"]);

    tell(&shell, summary("0001", &root, "Kept", false), cx);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["New Tab"], "closed there, so closed here");

    tell(&shell, summary("0002", &root, "Opened there", true), cx);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["Opened there"]);
}

#[gpui_kit::test]
fn a_tab_closed_then_opened_again_is_not_undone_by_word_of_its_closing(cx: &mut TestAppContext) {
    let root = repo("tabs-echo", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let (cwd, id) = (root.clone(), ThreadId("0001".into()));
    let (go, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let host = StandIn::start("tabs-echo-host", move |request| {
        match request["method"].as_str().unwrap_or_default() {
            "threads.watch" => Reply::of(json!([summary("0001", &cwd, "Echoed", true)])),
            "threads.tab" => {
                let open = request["params"]["open"].as_bool().unwrap();
                if open {
                    gate.lock().unwrap().recv().unwrap();
                }
                Reply {
                    events: vec![told(&summary("0001", &cwd, "Echoed", open))],
                    result: Ok(json!({})),
                }
            }
            _ => Reply::of(json!({})),
        }
    });
    let chats = chats_of(&shell, cx);
    chats.update(cx, |chats, cx| {
        chats.use_over(host.connecting(), cx);
        chats.connect(cx);
    });
    until(cx, "the list brings the chat's tab back", |cx| {
        draw(window, cx);
        tabs(&shell, cx) == ["Echoed"]
    });

    shell.update(cx, |shell, cx| {
        shell.workspace.close_chat_panes(HostId::This, &id);
        shell.chat_tabs.retain(&shell.workspace, cx);
        shell.add_chat(&WorktreeId::here(&root), id.clone(), "claude", true, cx);
        shell.chat_tabs.retain(&shell.workspace, cx);
    });
    let says_closed = |cx: &mut TestAppContext| {
        chats.read_with(cx, |chats, _| chats.summary(&id).is_some_and(|it| !it.tab_open))
    };
    until(cx, "word of the closing comes", says_closed);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["Echoed"], "the closing's word doesn't close it again");

    go.send(()).unwrap();
    until(cx, "the opening settles", |cx| {
        chats.read_with(cx, |chats, _| chats.settling.is_empty())
    });
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["Echoed"]);
    assert_eq!(host.of("threads.tab").len(), 2);
}

#[gpui_kit::test]
fn a_chat_made_here_gets_one_tab_though_word_of_it_comes_before_the_answer(
    cx: &mut TestAppContext,
) {
    let root = repo("tabs-made", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let made_id = "0193a2f0-6c1e-7b3a-9f21-000000000001";
    let cwd = root.clone();
    let host = StandIn::start("tabs-made-host", move |request| {
        match request["method"].as_str().unwrap_or_default() {
            "threads.create" => {
                let mut thread = snapshot(made_id, 1, Vec::new()).thread;
                thread.cwd = cwd.to_string_lossy().into_owned();
                Reply {
                    events: vec![told(&summary(made_id, &cwd, "Made here", true))],
                    result: Ok(serde_json::to_value(thread).unwrap()),
                }
            }
            _ => Reply::of(json!({})),
        }
    });
    let chats = chats_of(&shell, cx);
    chats.update(cx, |chats, cx| chats.use_over(host.connecting(), cx));
    shell.update(cx, |shell, cx| shell.new_tab(PaneKind::Chat, cx));
    draw(window, cx);
    let pane = shell.read_with(cx, |shell, _| {
        shell.workspace.branch().unwrap().tabs()[0].first().id
    });

    let answer = Rc::new(RefCell::new(None));
    let creating = chats.update(cx, |chats, cx| {
        chats.create(Settings::default().to_create(&root), cx)
    });
    let answered = Rc::clone(&answer);
    cx.update(|cx| {
        cx.spawn(async move |_| *answered.borrow_mut() = Some(creating.await))
            .detach();
    });
    let id = ThreadId(made_id.into());
    until(cx, "the chat is made and word of it is in", |cx| {
        answer.borrow().is_some() && chats.read_with(cx, |chats, _| chats.summary(&id).is_some())
    });
    draw(window, cx);
    assert_eq!(tabs(&shell, cx).len(), 1, "word of it gives it no tab of its own");

    shell.update(cx, |shell, cx| shell.chat_created(pane, &id, cx));
    until(cx, "the making settles", |cx| {
        chats.read_with(cx, |chats, _| chats.settling.is_empty())
    });
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["Made here"]);
    assert!(host.of("threads.tab").is_empty(), "the host made it with its tab open");
}
