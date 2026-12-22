//! Tabs as the tab operations change them: opened of each kind, listed, selected, moved,
//! closed and reopened; and what `app_status` says of the window, its panels and its settings
//! pages.

use std::path::Path;

use gpui_kit::TestAppContext;
use koyo_app_api::ErrorCode;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{ContainerState, Head, Listing, Worktree};
use serde_json::{Value, json};
use koyo_agent::harness;

use super::{call, controlled, read_shell, terminal};
use crate::workspace_service::stand_in::{checkout, main_checkout};
use crate::browser::profiles::By;
use crate::editor::{At, Place, Show};
use crate::model::{Browser, Content, NewPane, Pane, PaneKind};
use crate::navigation::SettingsPage;
use crate::place::{HostId, Seat};
use crate::projects::WorktreeRead;
use crate::settings::{self, Harness};
use crate::shell::ToggleBottomPanel;
use crate::test_support::{draw, repo, select, terminals_listed};

/// The kinds of the selected worktree's tabs' panes, the shown tab's in brackets.
fn shown_tabs(listed: &Value) -> Vec<String> {
    let tabs = listed["worktrees"][0]["tabs"].as_array().unwrap();
    (tabs.iter())
        .map(|tab| {
            let kinds: Vec<&str> = (tab["panes"].as_array().unwrap().iter())
                .map(|pane| pane["kind"].as_str().unwrap())
                .collect();
            let name = kinds.join("|");
            if tab["selected"] == json!(true) {
                format!("[{name}]")
            } else {
                name
            }
        })
        .collect()
}

#[gpui_kit::test]
fn tabs_open_select_move_close_and_reopen(cx: &mut TestAppContext) {
    let root = repo(
        "control-tabs",
        &[("README.md", "hi\n"), ("src/lib.rs", "pub fn a() {}\n")],
    );
    let rig = controlled("control-tabs", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let chat = call(&agent, "tab_open", json!({ "kind": "chat" }), cx).unwrap();
    assert_eq!(chat["tab"], json!(0));
    assert_eq!(chat["worktree"], json!(root));
    let file =
        json!({ "kind": "editor", "file": "src/lib.rs", "line": 1, "column": 5, "select": true });
    let editor = call(&agent, "tab_open", file, cx).unwrap();
    assert_eq!(editor["tab"], json!(1));
    let page = json!({ "kind": "browser", "url": "https://example.com/", "place": "beside", "select": false });
    let browser = call(&agent, "tab_open", page, cx).unwrap();
    assert_eq!(browser["tab"], json!(2), "beside the shown tab");
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    assert_eq!(
        shown_tabs(&listed),
        ["chat", "[editor]", "browser"],
        "opened unselected, it isn't shown"
    );
    let panes = &listed["worktrees"][0]["tabs"];
    assert_eq!(panes[1]["panes"][0]["kind"], json!("editor"));
    let asked = read_shell(&rig, cx, |shell, cx| {
        let id = editor["pane"].as_u64()?;
        let workspace = &shell.shared.read(cx).workspace;
        let (found, _) = workspace.find_pane(|pane| pane.id == id)?;
        let tab = workspace.tab(found)?;
        let opened = tab.panes().into_iter().find(|pane| pane.id == id)?;
        Some(opened.editor()?.read(cx).asked().to_vec())
    });
    let place = Place {
        path: root.join("src/lib.rs"),
        at: Some(At {
            line: 1,
            column: Some(5),
        }),
    };
    assert_eq!(asked, Some(vec![Show::File(place)]), "the Editor shows the file");
    assert_eq!(panes[2]["panes"][0]["url"], json!("https://example.com/"));
    assert_eq!(panes[0]["layout"], json!({ "pane": chat["pane"] }));
    let shown = call(&agent, "tab_select", json!({ "pane": chat["pane"] }), cx).unwrap();
    assert_eq!(shown["pane"], chat["pane"]);
    let moved = call(
        &agent,
        "tab_move",
        json!({ "pane": chat["pane"], "to": 9 }),
        cx,
    )
    .unwrap();
    assert_eq!(moved["tab"], json!(2), "past the end is the end");
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    assert_eq!(shown_tabs(&listed), ["editor", "browser", "[chat]"]);
    call(&agent, "tab_close", json!({ "pane": chat["pane"] }), cx).unwrap();
    let reopened = call(&agent, "tab_reopen", json!({}), cx).unwrap();
    assert_eq!(
        (reopened["pane"].clone(), reopened["tab"].clone()),
        (chat["pane"].clone(), json!(2))
    );
    let refused = call(&agent, "tab_reopen", json!({}), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound, "nothing closed is left");
    let all = call(&agent, "tab_list", json!({ "all": true }), cx).unwrap();
    assert_eq!(all["worktrees"].as_array().unwrap().len(), 1);
    assert!(all["persons"].is_object(), "every worktree's tabs come with the person's pages");
    let worktrees = json!({ "all": true, "persons": false });
    let worktrees = call(&agent, "tab_list", worktrees, cx).unwrap();
    assert_eq!(worktrees["worktrees"], all["worktrees"]);
    assert!(worktrees["persons"].is_null(), "asked without them, the person's pages don't come");
}

/// Each kind of pane as `tab_list` lists it: what it is, and what it shows: a page's address, a
/// viewer's file whether it's open or waits for its tab to be shown, a terminal's handle; of
/// the Editor, nothing but that it's the Editor.
#[gpui_kit::test]
fn tab_list_says_what_each_kind_of_pane_shows(cx: &mut TestAppContext) {
    let root = repo(
        "control-tabs-kinds",
        &[("README.md", "hi\n"), ("shot.png", "not drawn\n")],
    );
    let rig = controlled("control-tabs-kinds", &[&root], cx);
    select(&rig.shell, &root, cx);
    let waiting = Pane::of_unopened_viewer(root.join("shot.png"));
    rig.shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, _| {
            shared
                .workspace
                .push_tab(by, crate::model::Tab::Single(waiting));
            shared.workspace.new_tab(by, NewPane::Chat);
        });
    });
    terminals_listed(&rig.shell, &root, &[("term_kinds", "zsh")], cx);
    let agent = terminal("term_1");
    let opened = [
        json!({ "kind": "browser", "url": "https://example.com/" }),
        json!({ "kind": "editor", "file": "README.md" }),
        json!({ "kind": "desktop" }),
        json!({ "kind": "device" }),
    ];
    for spec in opened {
        call(&agent, "tab_open", spec, cx).unwrap();
    }
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let mut said: Vec<Value> = (listed["worktrees"][0]["tabs"].as_array().unwrap().iter())
        .map(|tab| {
            let pane = &tab["panes"][0];
            let shows = ["kind", "url", "file", "terminal"];
            Value::Object(shows.iter().map(|key| ((*key).to_owned(), pane[key].clone())).collect())
        })
        .collect();
    let pane = |kind: &str| json!({ "kind": kind, "url": null, "file": null, "terminal": null });
    let mut expected = vec![
        json!({ "kind": "viewer", "url": null, "file": root.join("shot.png"), "terminal": null }),
        pane("chat"),
        json!({ "kind": "terminal_group", "url": null, "file": null, "terminal": "term_kinds" }),
        json!({ "kind": "browser", "url": "https://example.com/", "file": null, "terminal": null }),
        pane("editor"),
        pane("desktop"),
        pane("device"),
    ];
    said.sort_by_key(Value::to_string);
    expected.sort_by_key(Value::to_string);
    assert_eq!(said, expected);
    let group = (listed["worktrees"][0]["tabs"].as_array().unwrap().iter())
        .map(|tab| &tab["panes"][0])
        .find(|pane| pane["kind"] == "terminal_group")
        .unwrap();
    assert_eq!(
        group["terminals"],
        json!([{ "terminal": "term_kinds", "title": "zsh" }]),
        "a group lists its terminals"
    );
}

#[gpui_kit::test]
fn a_tab_is_refused_what_its_kind_doesnt_take(cx: &mut TestAppContext) {
    let root = repo("control-tabs-refused", &[("README.md", "hi\n")]);
    let rig = controlled("control-tabs-refused", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let refused = call(
        &agent,
        "tab_open",
        json!({ "kind": "chat", "url": "https://example.com" }),
        cx,
    );
    assert_eq!(refused.unwrap_err().code, ErrorCode::InvalidInput);
    let refused = call(
        &agent,
        "tab_open",
        json!({ "kind": "editor", "file": "missing.rs" }),
        cx,
    );
    assert_eq!(refused.unwrap_err().code, ErrorCode::NotFound);
    let refused = call(
        &agent,
        "tab_open",
        json!({ "kind": "terminal", "terminal": "term_gone" }),
        cx,
    );
    assert_eq!(refused.unwrap_err().code, ErrorCode::NotFound);
    let refused = call(&agent, "tab_open", json!({ "kind": "terminal" }), cx);
    let refused = refused.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert!(
        refused.message.contains("terminal_open"),
        "says what opens a new one: {refused}"
    );
    let refused = call(&agent, "tab_select", json!({ "pane": 999_999 }), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    let kinds = read_shell(&rig, cx, |shell, cx| {
        let tabs = (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .unwrap()
            .tabs();
        tabs.iter()
            .map(|tab| tab.first().kind())
            .collect::<Vec<_>>()
    });
    assert_eq!(kinds, [PaneKind::Launcher], "nothing opened but the branch's launcher pane");
}

/// The Editor's tab closes as any tab does: what the workbench holds is its own, `tab_list`
/// says nothing of it, and nothing of it refuses the close.
#[gpui_kit::test]
fn the_editors_tab_closes_as_any_tab_does(cx: &mut TestAppContext) {
    let root = repo("control-tabs-editor", &[("README.md", "hi\n")]);
    let rig = controlled("control-tabs-editor", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let opened = json!({ "kind": "editor", "file": "README.md" });
    let pane = call(&agent, "tab_open", opened, cx).unwrap()["pane"].clone();
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let listed = &listed["worktrees"][0]["tabs"][0]["panes"][0];
    assert_eq!(listed["kind"], json!("editor"));
    assert!(listed.get("file").is_none() && listed.get("unsaved").is_none(), "{listed}");
    call(&agent, "tab_close", json!({ "pane": pane }), cx).unwrap();
}

#[gpui_kit::test]
fn app_status_says_what_the_window_shows(cx: &mut TestAppContext) {
    let root = repo("control-layout", &[("README.md", "hi\n")]);
    let rig = controlled("control-layout", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let status = |cx: &mut TestAppContext| call(&agent, "app_status", json!({}), cx).unwrap();
    let open = status(cx);
    assert_eq!((&open["windowOpen"], &open["sidebarOpen"]), (&json!(true), &json!(true)));
    assert_eq!(open["selected"]["worktree"], json!(root));
    assert_eq!(open["route"], json!("workspace"));
    rig.shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.set_sidebar_open(false, cx);
        (shell.shared).update(cx, |shared, cx| {
            shared.open_settings_page(by, Some(SettingsPage::KeyboardShortcuts), cx);
        });
    });
    cx.dispatch_action(rig.window, ToggleBottomPanel);
    let after = status(cx);
    assert_eq!((&after["sidebarOpen"], &after["bottomPanelOpen"]), (&json!(false), &json!(true)));
    assert_eq!(after["route"], json!("settings:keyboard"));
    let refused = call(&agent, "browser_read", json!({}), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound, "there's no page to read");
}

/// The Environment panel as `app_status` tells it: open on a worktree in Cloud an agent sets its
/// project's environment up in; a checkout here hasn't it, so it stays closed there.
#[gpui_kit::test]
fn app_status_says_the_environment_panel_is_open_where_a_worktree_has_it(cx: &mut TestAppContext) {
    let root = repo("control-environment", &[("README.md", "hi\n")]);
    let rig = controlled("control-environment", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let opened = |cx: &mut TestAppContext| {
        rig.shell
            .update(cx, |shell, cx| shell.set_environment_panel_open(true, cx));
        call(&agent, "app_status", json!({}), cx).unwrap()
    };
    let here = opened(cx);
    assert_eq!(here["environmentPanelOpen"], json!(false), "a checkout here has none");

    let project = Seat {
        host: HostId::Member(DeviceId::from_bytes([2; 32])),
        path: "/var/lib/koyo/projects/monorepo".into(),
    };
    let made = Worktree {
        container: Some(ContainerState::Running),
        ..checkout(
            Path::new("/var/lib/koyo/work/monorepo-environment"),
            Head::Branch("koyo/environment".into()),
            false,
        )
    };
    rig.shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let key = project.stand_in_key();
            shared.workspace.hold_project(&key, "monorepo".into(), project.clone());
            let listing = Listing {
                worktrees: vec![main_checkout(&project.path), made.clone()],
                user: None,
            };
            let read = WorktreeRead::of(WorktreeRead::number(), Ok(listing));
            shared.show_worktrees_on(&project, read, cx);
            assert!(shared.workspace.select_worktree(by, &made.id));
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_eq!(opened(cx)["environmentPanelOpen"], json!(true));
}

/// A tab brought back at launch and not shown yet: listed with its address and title, its page
/// answering `browser_unavailable` until its tab is shown, which makes it.
#[gpui_kit::test]
fn a_page_brought_back_waits_to_be_shown_for_the_browser_tools(cx: &mut TestAppContext) {
    let root = repo("control-unshown", &[("README.md", "hi\n")]);
    let rig = controlled("control-unshown", &[&root], cx);
    select(&rig.shell, &root, cx);
    let unloaded = crate::model::Unloaded {
        address: "https://example.com/".into(),
        favicon: None,
        restored: true,
        session: koyo_browser_ipc::Session::default(),
    };
    let pane = rig.shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(by, NewPane::Chat);
            let content = Content::Browser(Browser::waiting(unloaded, By::Person));
            let pane = Pane {
                title: "Example".into(),
                ..Pane::of(content)
            };
            let id = pane.id;
            let unit = shared.workspace.branch_mut(by).unwrap();
            unit.push(crate::model::Tab::Single(pane), by);
            cx.notify();
            id
        })
    });
    draw(rig.window, cx);
    let agent = terminal("term_1");
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let tabs = &listed["worktrees"][0]["tabs"];
    assert_eq!(tabs[1]["panes"][0]["url"], json!("https://example.com/"));
    let browsers = call(&agent, "browser_list", json!({}), cx).unwrap();
    let first = &browsers["pages"][0];
    assert_eq!(
        (
            first["pane"].clone(),
            first["url"].clone(),
            first["title"].clone()
        ),
        (json!(pane), json!("https://example.com/"), json!("Example"))
    );
    assert_eq!(first["viewport"]["width"], json!(0), "not laid out");
    let read = call(&agent, "browser_read", json!({ "pane": pane }), cx).unwrap_err();
    assert_eq!(read.code, ErrorCode::BrowserUnavailable);
    assert!(
        !read.retryable,
        "trying again never loads it: {}",
        read.message
    );
    assert!(read.message.contains("tab_select"), "{}", read.message);
    let unnamed = call(&agent, "browser_read", json!({}), cx).unwrap_err();
    assert_eq!(unnamed.code, ErrorCode::BrowserUnavailable, "the only page");

    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let waiting = &listed["worktrees"][0]["tabs"][1]["panes"][0]["pane"];
    call(&agent, "tab_select", json!({ "pane": waiting }), cx).unwrap();
    draw(rig.window, cx);
    let made = read_shell(&rig, cx, |shell, cx| {
        let unit = shell.shared.read(cx).workspace.branch(shell.win).unwrap();
        unit.tabs()[1].first().view().is_some()
    });
    assert!(made, "shown, its page is made");
    let browsers = call(&agent, "browser_list", json!({}), cx).unwrap();
    assert_eq!(browsers["pages"][0]["url"], json!("https://example.com/"));
}

/// A page an agent opens is the one its next call without `pane` means, though another tab, the
/// person's or another agent's, is the one shown.
#[gpui_kit::test]
fn a_page_an_agent_opens_is_the_one_its_next_call_means(cx: &mut TestAppContext) {
    let root = repo("control-opened-page", &[("README.md", "hi\n")]);
    let rig = controlled("control-opened-page", &[&root], cx);
    select(&rig.shell, &root, cx);
    let page = json!({ "kind": "browser", "url": "https://example.com/" });
    let mut shown = page.clone();
    shown["select"] = json!(true);
    let other = call(&terminal("term_2"), "tab_open", shown, cx).unwrap()["pane"].clone();
    let agent = terminal("term_1");
    let mine = call(&agent, "tab_open", page, cx).unwrap()["pane"].clone();
    assert_ne!(mine, other);

    let lease = call(&agent, "browser_claim", json!({}), cx).unwrap();
    assert_eq!(lease["pane"], mine, "not the page the window shows");
}

#[gpui_kit::test]
fn a_chat_an_agent_opens_runs_where_the_persons_provider_has_its_chats_run(
    cx: &mut TestAppContext,
) {
    let root = repo("control-chat-harness", &[("README.md", "hi\n")]);
    let rig = controlled("control-chat-harness", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let pane = |opened: Value| opened["pane"].as_u64().unwrap();
    let chat = json!({ "kind": "chat", "select": true });
    let hosted = pane(call(&agent, "tab_open", chat.clone(), cx).unwrap());
    cx.update(|cx| {
        let claude = harness::Harness::Claude;
        settings::update(cx, |settings| {
            settings.chat_cli_mut(claude).runs_in = Harness::Cli;
        });
    });
    let in_cli = pane(call(&agent, "tab_open", chat, cx).unwrap());
    let split = json!({ "split": { "pane": in_cli, "edge": "right" }, "kind": "chat" });
    let beside = pane(call(&agent, "tab_open", split, cx).unwrap());
    let runs_in_cli = read_shell(&rig, cx, |shell, cx| {
        let unit = shell.shared.read(cx).workspace.branch(shell.win).unwrap();
        [hosted, in_cli, beside].map(|pane| unit.pane(pane).unwrap().cli_chat().is_some())
    });
    assert_eq!(runs_in_cli, [false, true, true]);
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    assert_eq!(shown_tabs(&listed), ["chat", "[chat|chat]"]);
}

/// A worktree named by its id, as a device of the pool names one on any host, lists the tabs
/// its checkout's path lists.
#[gpui_kit::test]
fn a_worktree_named_by_its_id_lists_the_tabs_its_path_does(cx: &mut TestAppContext) {
    let root = repo("control-tabs-id", &[("README.md", "hi\n")]);
    let rig = controlled("control-tabs-id", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    call(&agent, "tab_open", json!({ "kind": "chat" }), cx).unwrap();
    let id = read_shell(&rig, cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        workspace.branch(shell.win).unwrap().id.0.clone()
    });
    let by_path = call(&agent, "tab_list", json!({ "worktree": root }), cx).unwrap();
    let by_id = call(&agent, "tab_list", json!({ "worktree": id }), cx).unwrap();
    assert_eq!(by_id, by_path);
    assert_eq!(by_id["worktrees"][0]["tabs"].as_array().map(Vec::len), Some(1));
}
