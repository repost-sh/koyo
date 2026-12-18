//! A chat's tab closing, as the host hears of it against a stand-in: a chat no pane shows any
//! more is stopped by `SetThreadTab`, a person closing a chat at work is asked first, an agent
//! is refused unless it discards, the person on a device of the pool, who asked themself there,
//! is asked nothing, and a window closing tells the host nothing.

use std::path::PathBuf;

use gpui_kit::{Entity, TestAppContext};
use koyo_agent::ids::ThreadId;
use koyo_agent::methods::UpdateParams;
use koyo_agent::model::{Status, ThreadSummary};
use koyo_app_api::{ErrorCode, Scope};
use serde_json::json;

use super::chats::{hears, summary};
use super::host::{Heard, stand_in};
use super::{
    Rig, allow, call, controlled, device, external, hello, op, read_shell, send, taken, terminal,
};
use crate::chat::{ChatTabs, Chats};
use crate::place::{HostId, Seat};
use crate::test_support::{close_shown, repo, select};

/// What the stand-in host hears of chat "one"'s tabs, from the shell's chats.
struct Told {
    heard: Heard,
    chats: Entity<Chats>,
    id: ThreadId,
}

impl Told {
    /// Each `SetThreadTab` the host heard, once it has answered all asked of it so far, which
    /// asking it once more after waits for, as the client asks in order: the chat's id and
    /// whether a tab shows it.
    fn tabs(&self, cx: &mut TestAppContext) -> Vec<(String, bool)> {
        cx.run_until_parked();
        let asked = (self.chats).read_with(cx, |chats, _| {
            chats.change(UpdateParams::of(self.id.clone()))
        });
        futures::executor::block_on(asked).unwrap();
        (self.heard.of("SetThreadTab").iter())
            .map(|tab| {
                let id = tab["threadId"].as_str().unwrap().to_owned();
                (id, tab["open"].as_bool().unwrap())
            })
            .collect()
    }
}

/// The checkout `rig` shows.
fn checkout(rig: &Rig, cx: &TestAppContext) -> PathBuf {
    read_shell(rig, cx, |shell, cx| {
        (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .unwrap()
            .worktree
            .path
            .clone()
    })
}

/// A checkout of `name`'s with chat "one", at work unless `idle`, which the shell has heard of
/// from a stand-in host.
fn chat_one(name: &str, idle: bool, cx: &mut TestAppContext) -> (Rig, Told) {
    let root = repo(name, &[("README.md", "hi\n")]);
    let rig = controlled(name, &[&root], cx);
    select(&rig.shell, &root, cx);
    let heard = stand_in(&rig, cx);
    let listed = ThreadSummary {
        status: if idle { Status::Idle } else { Status::Working },
        needs: None,
        ..summary("one", &checkout(&rig, cx), "2026-11-04T10:00:00Z")
    };
    heard.keep(&listed);
    hears(&rig, vec![listed], cx);
    let chats = read_shell(&rig, cx, |shell, cx| shell.shared.read(cx).chats().clone());
    let id = ThreadId("one".into());
    (rig, Told { heard, chats, id })
}

/// Shows chat `id` in a tab of its own, as the launcher does: its pane.
fn show(rig: &Rig, id: &ThreadId, cx: &mut TestAppContext) -> u64 {
    let pane = rig.shell.update(cx, |shell, cx| shell.open_chat(HostId::This, id, cx));
    cx.run_until_parked();
    pane.expect("the chat's checkout is listed")
}

fn shows(rig: &Rig, id: &ThreadId, cx: &TestAppContext) -> bool {
    read_shell(rig, cx, |shell, cx| {
        ChatTabs::shown_by(&shell.shared.read(cx).workspace, &[])
            .contains(&(HostId::This, id.clone()))
    })
}

#[gpui_kit::test]
fn an_idle_chat_s_tab_closes_without_asking_and_the_host_hears_it_closed_and_reopened(
    cx: &mut TestAppContext,
) {
    let (rig, told) = chat_one("chat-tab-closes", true, cx);
    show(&rig, &told.id, cx);
    assert_eq!(told.tabs(cx), [("one".to_owned(), true)]);

    close_shown(rig.window, &rig.shell, cx);
    assert!(!cx.has_pending_prompt(), "an idle chat closes without asking");
    assert!(!shows(&rig, &told.id, cx));
    assert_eq!(told.tabs(cx)[1], ("one".to_owned(), false));

    (rig.window)
        .update(cx, |_, window, cx| {
            rig.shell.update(cx, |shell, cx| shell.reopen_closed_tab(window, cx));
        })
        .unwrap();
    assert!(shows(&rig, &told.id, cx), "⌘⇧T brings it back");
    assert_eq!(told.tabs(cx)[2], ("one".to_owned(), true));
}

#[gpui_kit::test]
fn a_working_chat_asks_first_and_cancelling_keeps_its_tab_and_the_chat(
    cx: &mut TestAppContext,
) {
    let (rig, told) = chat_one("chat-tab-asks", false, cx);
    show(&rig, &told.id, cx);

    close_shown(rig.window, &rig.shell, cx);
    let (question, detail) = cx.pending_prompt().expect("the person is asked");
    assert_eq!(question, "Close Chat one?");
    assert_eq!(detail, "It's working. Closing stops it.");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(shows(&rig, &told.id, cx), "cancelled, the tab stays");

    close_shown(rig.window, &rig.shell, cx);
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert!(!shows(&rig, &told.id, cx));
    assert_eq!(
        told.tabs(cx),
        [("one".to_owned(), true), ("one".to_owned(), false)],
        "the cancelled close told the host nothing"
    );
}

#[gpui_kit::test]
fn a_chat_another_tab_still_shows_closes_without_asking_and_goes_on(cx: &mut TestAppContext) {
    let (rig, told) = chat_one("chat-tab-twice", false, cx);
    let root = checkout(&rig, cx);
    rig.shell.update(cx, |shell, cx| {
        let at = Seat::here(&root);
        shell.shared.update(cx, |shared, cx| {
            shared.add_chat(&at, told.id.clone(), "claude", false, cx)
        });
        shell.shared.update(cx, |shared, cx| {
            shared.add_chat(&at, told.id.clone(), "claude", true, cx)
        });
    });
    cx.run_until_parked();

    close_shown(rig.window, &rig.shell, cx);
    assert!(!cx.has_pending_prompt(), "closing doesn't stop it");
    assert!(shows(&rig, &told.id, cx));
    assert_eq!(told.tabs(cx), [("one".to_owned(), true)]);
}

#[gpui_kit::test]
fn closing_the_window_leaves_its_chats_as_they_were(cx: &mut TestAppContext) {
    let (rig, told) = chat_one("chat-window-closes", false, cx);
    show(&rig, &told.id, cx);
    assert_eq!(told.tabs(cx), [("one".to_owned(), true)]);
    let shell = rig.shell.downgrade();

    drop(rig.shell);
    (rig.window.update(cx, |_, window, _| window.remove_window())).unwrap();
    cx.run_until_parked();
    assert!(shell.upgrade().is_none(), "the window's shell is let go");
    assert_eq!(
        told.tabs(cx),
        [("one".to_owned(), true)],
        "nothing was told after the window closed"
    );
}

#[gpui_kit::test]
fn an_agent_closing_a_working_chat_is_refused_unless_it_discards(cx: &mut TestAppContext) {
    let (rig, told) = chat_one("chat-tab-agent", false, cx);
    let pane = show(&rig, &told.id, cx);

    for operation in ["tab_close", "pane_close"] {
        let refused = call(&terminal("term_1"), operation, json!({ "pane": pane }), cx);
        let refused = refused.unwrap_err();
        assert_eq!(refused.code, ErrorCode::ChatAtWork, "{operation}");
        let chats = koyo_app_api::Details::Chats {
            chats: vec!["Chat one".into()],
        };
        assert_eq!(refused.details, Some(chats));
    }
    assert!(shows(&rig, &told.id, cx));

    allow("Claude Code", &Scope::ALL, cx);
    let closing = send(
        &external("Claude Code"),
        None,
        op("tab_close", json!({ "pane": pane, "discard": true })),
        cx,
    );
    cx.run_until_parked();
    let (question, detail) = cx.pending_prompt().expect("the person is asked");
    assert!(question.contains("stopping a chat"), "{question}");
    assert!(detail.contains("Chat one"), "{detail}");
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    let closed = taken(&closing).unwrap().unwrap();
    assert!(closed["reopen"].is_u64(), "{closed}");
    assert!(!shows(&rig, &told.id, cx));
    assert_eq!(told.tabs(cx)[1], ("one".to_owned(), false));
}

#[gpui_kit::test]
fn the_person_on_a_device_closing_a_working_chat_is_asked_nothing_in_the_window(
    cx: &mut TestAppContext,
) {
    let (rig, told) = chat_one("chat-tab-device", false, cx);
    let pane = show(&rig, &told.id, cx);
    let phone = device("00ff");
    assert_eq!(hello(&phone, cx).unwrap().grant, Scope::DEVICE.to_vec());

    let refused = call(&phone, "pane_close", json!({ "pane": pane }), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::ChatAtWork, "the phone asks its person first");
    let closed = call(&phone, "pane_close", json!({ "pane": pane, "discard": true }), cx);
    assert!(!cx.has_pending_prompt(), "the window asks nothing");
    assert!(closed.unwrap()["reopen"].is_u64());
    assert!(!shows(&rig, &told.id, cx));
    assert_eq!(told.tabs(cx)[1], ("one".to_owned(), false));
}
