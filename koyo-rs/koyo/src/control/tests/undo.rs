//! Closes undone, as a phone's Undo or an agent brings back what it closed: a pane closed out of
//! its split back where it was, or beside the pane it was next to once the split changed; a
//! tab whose last pane closed back at its place; and what the tab list says of a tab's panes, the
//! pane the person is in and the chat a pane shows, a split showing a chat there already.

use gpui_kit::TestAppContext;
use koyo_app_api::ErrorCode;
use serde_json::{Value, json};

use super::chats::{hears, summary};
use super::{call, controlled, device, terminal};
use crate::model::{Tab, TermRef};
use crate::place::HostId;
use crate::test_support::{repo, select, terminals_listed};

/// The selected worktree's tabs, as `tab_list` lists them.
fn tabs(listed: &Value) -> &Vec<Value> {
    listed["worktrees"][0]["tabs"].as_array().unwrap()
}

/// A chat pane, in a tab of its own.
fn chat_tab(cx: &mut TestAppContext) -> Value {
    let opened = call(&terminal("term_1"), "tab_open", json!({ "kind": "chat" }), cx);
    opened.unwrap()["pane"].clone()
}

/// A new chat pane at `edge` of `pane`.
fn split(pane: &Value, edge: &str, cx: &mut TestAppContext) -> Value {
    let asked = json!({ "split": { "pane": pane, "edge": edge }, "kind": "chat" });
    call(&terminal("term_1"), "tab_open", asked, cx).unwrap()["pane"].clone()
}

#[gpui_kit::test]
fn a_pane_closed_out_of_its_split_comes_back_where_it_was(cx: &mut TestAppContext) {
    let root = repo("control-undo-pane", &[("README.md", "hi\n")]);
    let rig = controlled("control-undo-pane", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let a = chat_tab(cx);
    let b = split(&a, "right", cx);
    let c = split(&b, "bottom", cx);
    rig.shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, _| {
            let (at, _) = shared.workspace.find_pane(|pane| Some(pane.id) == c.as_u64()).unwrap();
            let Some(Tab::Split(beside)) = shared.workspace.tab_mut(at) else {
                panic!("a split");
            };
            let Tab::Split(under) = &mut beside.second else {
                panic!("a split in it");
            };
            under.ratio = 0.7;
        });
    });
    let before = call(&agent, "tab_list", json!({}), cx).unwrap();

    let closed = call(&agent, "pane_close", json!({ "pane": c }), cx).unwrap();
    let reopen = closed["reopen"].clone();
    assert!(reopen.is_u64(), "{closed}");
    let after = call(&agent, "tab_list", json!({}), cx).unwrap();
    let row = json!({ "axis": "row", "ratio": 0.5, "first": { "pane": a }, "second": { "pane": b } });
    assert_eq!(tabs(&after)[0]["layout"], row);

    let back = call(&agent, "tab_reopen", json!({ "closed": reopen }), cx).unwrap();
    assert_eq!((back["pane"].clone(), back["tab"].clone()), (c, json!(0)));
    let again = call(&agent, "tab_list", json!({}), cx).unwrap();
    assert_eq!(tabs(&again)[0]["layout"], tabs(&before)[0]["layout"]);

    let gone = call(&agent, "tab_reopen", json!({ "closed": reopen }), cx).unwrap_err();
    assert_eq!(gone.code, ErrorCode::NotFound, "a close comes back once");
}

#[gpui_kit::test]
fn a_pane_whose_split_changed_comes_back_beside_the_pane_it_was_next_to(
    cx: &mut TestAppContext,
) {
    let root = repo("control-undo-beside", &[("README.md", "hi\n")]);
    let rig = controlled("control-undo-beside", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let a = chat_tab(cx);
    let b = split(&a, "right", cx);
    let c = split(&b, "bottom", cx);
    let closed = call(&agent, "pane_close", json!({ "pane": c }), cx).unwrap();
    let d = split(&b, "right", cx);

    call(&agent, "tab_reopen", json!({ "closed": closed["reopen"] }), cx).unwrap();
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let column = json!({ "axis": "column", "ratio": 0.5, "first": { "pane": b }, "second": { "pane": c } });
    let beside = json!({ "axis": "row", "ratio": 0.5, "first": column, "second": { "pane": d } });
    assert_eq!(tabs(&listed)[0]["layout"]["second"], beside);
}

#[gpui_kit::test]
fn a_tab_whose_last_pane_closed_comes_back_at_its_place(cx: &mut TestAppContext) {
    let root = repo("control-undo-tab", &[("README.md", "hi\n")]);
    let rig = controlled("control-undo-tab", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let first = chat_tab(cx);
    let second = chat_tab(cx);
    chat_tab(cx);

    let closed = call(&agent, "pane_close", json!({ "pane": second }), cx).unwrap();
    assert_eq!(tabs(&call(&agent, "tab_list", json!({}), cx).unwrap()).len(), 2);
    let closed_first = call(&agent, "tab_close", json!({ "pane": first }), cx).unwrap();
    assert!(closed_first["reopen"].is_u64());

    let back = call(&agent, "tab_reopen", json!({ "closed": closed["reopen"] }), cx).unwrap();
    assert_eq!(back["pane"], second);
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    assert_eq!(tabs(&listed)[back["tab"].as_u64().unwrap() as usize]["panes"][0]["pane"], second);
    let newest = call(&agent, "tab_reopen", json!({}), cx).unwrap();
    assert_eq!(newest["pane"], first, "without `closed`, the close made last");
}

#[gpui_kit::test]
fn the_tab_list_says_the_pane_a_tab_is_in_and_the_chat_a_split_shows(cx: &mut TestAppContext) {
    let root = repo("control-undo-chat", &[("README.md", "hi\n")]);
    let rig = controlled("control-undo-chat", &[&root], cx);
    select(&rig.shell, &root, cx);
    hears(&rig, vec![summary("made-on-the-phone", &root, "2026-12-14T10:00:00Z")], cx);
    let agent = terminal("term_1");
    let a = chat_tab(cx);
    let asked = json!({ "split": { "pane": a, "edge": "right" }, "kind": "chat", "chat": "made-on-the-phone" });
    let shown = call(&agent, "tab_open", asked, cx).unwrap()["pane"].clone();
    call(&agent, "tab_select", json!({ "pane": shown }), cx).unwrap();

    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let tab = &tabs(&listed)[0];
    assert_eq!(tab["current"], shown);
    assert_eq!(tab["panes"][1]["chat"], json!("made-on-the-phone"));
    assert_eq!(tab["panes"][0].get("chat"), None, "a new chat has none until it's sent");

    let elsewhere =
        json!({ "split": { "pane": a, "edge": "left" }, "kind": "chat", "chat": "no-such-chat" });
    let refused = call(&agent, "tab_open", elsewhere, cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    let stray = json!({ "split": { "pane": a, "edge": "left" }, "kind": "terminal", "chat": "made-on-the-phone" });
    let refused = call(&agent, "tab_open", stray, cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
}

/// Closed by an agent, a tab's terminal runs on to come back with it; closed by the person on
/// their phone, which asked them there, it ends, as closing the tab in the window ends it.
#[gpui_kit::test]
fn a_close_from_the_persons_phone_ends_the_terminal_and_an_agents_leaves_it_running(
    cx: &mut TestAppContext,
) {
    let root = repo("control-close-ends", &[("README.md", "hi\n")]);
    let rig = controlled("control-close-ends", &[&root], cx);
    select(&rig.shell, &root, cx);
    terminals_listed(&rig.shell, &root, &[("term_9", "server")], cx);
    cx.run_until_parked();
    let server = TermRef {
        host: HostId::This,
        handle: koyo_term_control::Handle("term_9".into()),
    };
    let ended = |cx: &TestAppContext| {
        cx.read(|cx| rig.shell.read(cx).shared.read(cx).terminals.renews(&server))
    };
    let agent = terminal("term_1");
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let pane = tabs(&listed).last().unwrap()["panes"][0]["pane"].clone();
    let closed = call(&agent, "tab_close", json!({ "pane": pane }), cx).unwrap();
    assert!(!ended(cx), "an agent's close leaves it running");
    let back = json!({ "closed": closed["reopen"] });
    let pane = call(&agent, "tab_reopen", back, cx).unwrap()["pane"].clone();
    call(&device("00ff"), "tab_close", json!({ "pane": pane }), cx).unwrap();
    assert!(ended(cx), "the person's ends it");
}
