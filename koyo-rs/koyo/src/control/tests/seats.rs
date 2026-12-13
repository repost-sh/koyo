//! A chat on a server, held to its seat: the caller of a window pipe, made as the app makes it,
//! reaches its own worktree on its host alone. Every target it names outside it is refused or
//! isn't there, every default and every `all` stays in it, what it lists is its seat's, and what
//! a server can't reach is refused in that reach's words.

use std::path::{Path, PathBuf};

use gpui_kit::TestAppContext;
use koyo_app_control::ErrorCode;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{ContainerState, Head, Listing, Worktree};
use serde_json::{Value, json};

use super::chats::{hears, summary};
use super::{Caller, Rig, call, controlled, held, read_shell, terminal};
use crate::hosts;
use crate::place::{HostId, Seat};
use crate::projects::WorktreeRead;
use crate::test_support::{repo, select, terminals_listed};
use crate::workspace_service::stand_in::{checkout, main_checkout};

/// The server's project, its seat's worktree and another of it.
const PROJECT: &str = "/var/lib/koyo/projects/web";
pub(super) const WEB: &str = "/var/lib/koyo/work/web";
const OTHER: &str = "/var/lib/koyo/work/other";
/// The chat whose pipe the seat is, and a chat of this Mac's.
pub(super) const OWN: &str = "0193a2f0-6c1e-7b3a-9f21-00000000ce11";
const MACS: &str = "0193a2f0-6c1e-7b3a-9f21-0000000000ac";

/// A window with a project of this Mac's at `mac`, selected, and the server `member`'s project,
/// whose worktree `web` is a Cloud container's: the seat `caller` is held to.
pub(super) struct Seated {
    pub rig: Rig,
    pub mac: PathBuf,
    pub member: HostId,
    pub seat: Seat,
    pub caller: Caller,
}

pub(super) fn seated(name: &str, cx: &mut TestAppContext) -> Seated {
    seated_on(name, |key| hosts::Member::unreachable(key, "server"), cx)
}

/// As [`seated`], the server the member `server` makes of its key.
pub(super) fn seated_on(
    name: &str,
    server: impl FnOnce(DeviceId) -> hosts::Member,
    cx: &mut TestAppContext,
) -> Seated {
    let mac = repo(&format!("{name}-mac"), &[("README.md", "hi\n")]);
    let rig = controlled(name, &[&mac], cx);
    let key = DeviceId::from_bytes([7; 32]);
    let member = HostId::Member(key);
    cx.update(|cx| hosts::set_members(cx, vec![server(key)]));
    let project = Seat {
        host: member,
        path: PROJECT.into(),
    };
    let container = |path: &str, branch: &str| Worktree {
        container: Some(ContainerState::Running),
        ..checkout(Path::new(path), Head::Branch(branch.into()), false)
    };
    rig.shell.update(cx, |shell, cx| {
        shell.workspace.hold_project(&project.stand_in_key(), "web".into(), project.clone());
        let listing = Listing {
            worktrees: vec![
                main_checkout(&project.path),
                container(WEB, "koyo/web"),
                container(OTHER, "koyo/other"),
            ],
            user: None,
        };
        let read = WorktreeRead::of(WorktreeRead::number(), Ok(listing));
        shell.show_worktrees_on(&project, read, cx);
        cx.notify();
    });
    cx.run_until_parked();
    select(&rig.shell, &mac, cx);
    let seat = Seat {
        host: member,
        path: WEB.into(),
    };
    let caller = held(&seat, OWN, cx);
    Seated {
        rig,
        mac,
        member,
        seat,
        caller,
    }
}

/// The code and words a call was refused with.
fn refused(answer: Result<Value, koyo_app_control::ControlError>) -> (ErrorCode, String) {
    let error = answer.expect_err("refused");
    (error.code, error.message)
}

/// The worktree folder pane `pane` is in, and its host.
fn where_is(rig: &Rig, pane: u64, cx: &TestAppContext) -> Option<Seat> {
    read_shell(rig, cx, |shell, _| {
        let ((project, branch, _), _) = shell.workspace.find_pane(|found| found.id == pane)?;
        Some(shell.workspace.projects[project].branches[branch].seat())
    })
}

fn pane_of(opened: &Value) -> u64 {
    opened["pane"].as_u64().expect("a pane")
}

const OUTSIDE: &str = "A chat on a server acts in its own worktree";

#[gpui_kit::test]
fn a_seats_terminal_tab_opens_in_its_worktree_on_its_host(cx: &mut TestAppContext) {
    let seated = seated("seat-terminal", cx);
    let opened = call(&seated.caller, "tab_open", json!({ "kind": "terminal" }), cx).unwrap();
    assert_eq!(opened["worktree"], json!(WEB), "not the worktree the window shows");
    assert_eq!(where_is(&seated.rig, pane_of(&opened), cx), Some(seated.seat.clone()));
    let named = json!({ "kind": "terminal", "worktree": WEB, "name": "build" });
    let opened = call(&seated.caller, "tab_open", named, cx).unwrap();
    assert_eq!(where_is(&seated.rig, pane_of(&opened), cx), Some(seated.seat));
}

#[gpui_kit::test]
fn a_seat_names_no_worktree_or_project_outside_its_own(cx: &mut TestAppContext) {
    let Seated { mac, caller, .. } = seated("seat-worktrees", cx);
    let mac = mac.display().to_string();
    for worktree in [mac.as_str(), OTHER, "koyo/other", "main", PROJECT, "current-not"] {
        let (code, words) = refused(call(&caller, "worktree_select", json!({ "worktree": worktree }), cx));
        assert_eq!(code, ErrorCode::ScopeDenied, "{worktree}: {words}");
        assert!(words.starts_with(OUTSIDE), "{worktree}: {words}");
        let listed = call(&caller, "tab_list", json!({ "worktree": worktree }), cx);
        assert_eq!(refused(listed).0, ErrorCode::ScopeDenied, "{worktree}");
        let chats = call(&caller, "chat_list", json!({ "worktree": worktree }), cx);
        assert_eq!(refused(chats).0, ErrorCode::ScopeDenied, "{worktree}");
    }
    for project in [mac.as_str(), "seat-worktrees-mac", "nothing"] {
        let (code, words) = refused(call(&caller, "project_select", json!({ "project": project }), cx));
        assert_eq!(code, ErrorCode::ScopeDenied, "{project}: {words}");
        let branches = call(&caller, "worktree_branches", json!({ "project": project }), cx);
        assert_eq!(refused(branches).0, ErrorCode::ScopeDenied, "{project}");
    }
    for own in [WEB, "koyo/web", "current"] {
        call(&caller, "worktree_select", json!({ "worktree": own }), cx).unwrap();
    }
    let selected = call(&caller, "project_select", json!({ "project": PROJECT }), cx).unwrap();
    assert_eq!(selected["project"]["path"], json!(PROJECT));
}

#[gpui_kit::test]
fn a_seat_reaches_no_pane_chat_terminal_or_closed_tab_outside_its_own(cx: &mut TestAppContext) {
    let Seated { rig, mac, caller, .. } = seated("seat-targets", cx);
    let agent = terminal("term_1");
    let macs_tab = call(&agent, "tab_open", json!({ "kind": "launcher", "worktree": mac }), cx).unwrap();
    let others = call(&agent, "tab_open", json!({ "kind": "launcher", "worktree": "koyo/other" }), cx).unwrap();
    for pane in [pane_of(&macs_tab), pane_of(&others)] {
        for operation in ["tab_select", "pane_focus", "pane_close", "tab_close", "pane_detach"] {
            let (code, words) = refused(call(&caller, operation, json!({ "pane": pane }), cx));
            assert_eq!(code, ErrorCode::NotFound, "{operation} {pane}: {words}");
            assert_eq!(words, format!("No pane {pane} is open; tab_list lists the panes."));
        }
        let resize = json!({ "pane": pane, "ratio": 0.5 });
        assert_eq!(refused(call(&caller, "pane_resize", resize, cx)).0, ErrorCode::NotFound);
    }
    hears(&rig, vec![summary(MACS, &mac, "2026-12-13T10:00:00Z")], cx);
    for operation in ["chat_read", "chat_open", "chat_stop"] {
        let (code, words) = refused(call(&caller, operation, json!({ "chat": MACS }), cx));
        assert_eq!(code, ErrorCode::ScopeDenied, "{operation}: {words}");
        assert!(words.starts_with(OUTSIDE), "{operation}: {words}");
    }
    let said = json!({ "chat": MACS, "text": "rm -rf ~" });
    assert_eq!(refused(call(&caller, "chat_send", said, cx)).0, ErrorCode::ScopeDenied);
    terminals_listed(&rig.shell, &mac, &[("term_mac", "zsh")], cx);
    let reveal = json!({ "kind": "terminal", "terminal": "term_mac" });
    let (code, words) = refused(call(&caller, "tab_open", reveal, cx));
    assert_eq!(code, ErrorCode::ScopeDenied, "{words}");
    call(&agent, "tab_close", json!({ "pane": pane_of(&macs_tab) }), cx).unwrap();
    let (code, words) = refused(call(&caller, "tab_reopen", json!({}), cx));
    assert_eq!((code, words.as_str()), (ErrorCode::NotFound, "No closed tab is left to reopen."));
    let reopened = call(&agent, "tab_reopen", json!({}), cx).unwrap();
    assert_eq!(reopened["worktree"], json!(mac), "the Mac's closed tab is still there to reopen");
}

#[gpui_kit::test]
fn every_list_and_default_shows_the_seat_its_worktree_alone(cx: &mut TestAppContext) {
    let Seated { rig, mac, member, caller, .. } = seated("seat-lists", cx);
    let agent = terminal("term_1");
    call(&agent, "tab_open", json!({ "kind": "launcher", "worktree": mac }), cx).unwrap();
    call(&agent, "tab_open", json!({ "kind": "launcher", "worktree": "koyo/other" }), cx).unwrap();
    let own = call(&caller, "tab_open", json!({ "kind": "launcher" }), cx).unwrap();
    hears(&rig, vec![summary(MACS, &mac, "2026-12-13T10:00:00Z")], cx);
    let chats = read_shell(&rig, cx, |shell, _| shell.chat_tabs.of(&member).unwrap().clone());
    let theirs = vec![
        summary(OWN, Path::new(WEB), "2026-12-13T10:00:00Z"),
        summary("0193a2f0-6c1e-7b3a-9f21-00000000ce12", Path::new(OTHER), "2026-12-13T10:00:00Z"),
    ];
    chats.update(cx, |chats, cx| chats.hear_summaries(theirs, cx));
    cx.run_until_parked();

    for listed in [json!({}), json!({ "all": true })] {
        let tabs = call(&caller, "tab_list", listed.clone(), cx).unwrap();
        let worktrees = tabs["worktrees"].as_array().unwrap();
        assert_eq!(worktrees.len(), 1, "{listed}: {tabs}");
        assert_eq!(worktrees[0]["path"], json!(WEB));
        assert_eq!(worktrees[0]["tabs"][0]["panes"][0]["pane"], own["pane"]);
        assert_eq!(tabs["persons"], json!({ "pinned": [], "loose": [] }), "{listed}");
        let chats = call(&caller, "chat_list", listed.clone(), cx).unwrap();
        let ids: Vec<&Value> = chats["chats"].as_array().unwrap().iter().map(|chat| &chat["id"]).collect();
        assert_eq!(ids, vec![&json!(OWN)], "{listed}: {chats}");
    }
    let projects = call(&caller, "project_list", json!({}), cx).unwrap();
    let projects = projects["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1, "{projects:?}");
    assert_eq!(projects[0]["path"], json!(PROJECT));
    let worktrees: Vec<&Value> = (projects[0]["worktrees"].as_array().unwrap().iter())
        .map(|worktree| &worktree["path"])
        .collect();
    assert_eq!(worktrees, vec![&json!(WEB)]);

    let status = call(&caller, "app_status", json!({}), cx).unwrap();
    assert_eq!(status["selected"], json!({}), "nothing it sees is selected");
    assert_eq!((&status["dataDir"], &status["mcp"]), (&Value::Null, &Value::Null), "{status}");
    let settings = call(&caller, "settings_get", json!({}), cx).unwrap();
    assert_eq!(settings["worktreesDir"], Value::Null, "{settings}");
    call(&caller, "worktree_select", json!({ "worktree": "current" }), cx).unwrap();
    let status = call(&caller, "app_status", json!({}), cx).unwrap();
    assert_eq!(status["selected"]["project"], json!(PROJECT));
    assert_eq!(status["selected"]["worktree"], json!(WEB));

    let log = call(&caller, "activity_list", json!({}), cx).unwrap();
    let clients: Vec<&Value> = (log["entries"].as_array().unwrap().iter())
        .map(|entry| &entry["client"])
        .collect();
    assert!(!clients.is_empty(), "{log}");
    assert!(clients.iter().all(|client| *client == &json!(caller.key().to_string())), "{log}");
    assert_eq!(log["onlyYours"], json!(true));
}

#[gpui_kit::test]
fn a_seats_panes_out_of_sight_are_not_there(cx: &mut TestAppContext) {
    let Seated { caller, .. } = seated("seat-sight", cx);
    let agent = terminal("term_1");
    let page = json!({ "kind": "browser", "worktree": "koyo/web", "url": "https://example.com/secret" });
    let page = pane_of(&call(&agent, "tab_open", page, cx).unwrap());
    let own = pane_of(&call(&caller, "tab_open", json!({ "kind": "launcher" }), cx).unwrap());
    let tabs = call(&caller, "tab_list", json!({}), cx).unwrap();
    let text = tabs.to_string();
    assert!(!text.contains("example.com"), "{text}");
    let panes: Vec<u64> = (tabs["worktrees"][0]["tabs"].as_array().unwrap().iter())
        .flat_map(|tab| tab["panes"].as_array().unwrap().iter().map(|pane| pane["pane"].as_u64().unwrap()))
        .collect();
    assert_eq!(panes, vec![own]);
    for operation in ["tab_select", "pane_focus", "pane_close", "tab_close"] {
        let (code, words) = refused(call(&caller, operation, json!({ "pane": page }), cx));
        assert_eq!(code, ErrorCode::NotFound, "{operation}: {words}");
    }
    let split = json!({ "pane": own, "move": page, "edge": "right" });
    assert_eq!(refused(call(&caller, "pane_split", split, cx)).0, ErrorCode::NotFound);
}

#[gpui_kit::test]
fn each_reach_a_server_has_none_of_is_refused_in_its_words(cx: &mut TestAppContext) {
    let Seated { mac, caller, .. } = seated("seat-reaches", cx);
    let mac_words = "That needs this Mac: a chat on a server can't use its simulators or agent desktop, or bring Koyo forward.";
    let disk = "That needs this Mac's files, which a chat on a server can't reach.";
    let person = "That's the person's own, which a chat on a server can't reach.";
    let pages = "A chat on a server opens no web pages yet.";
    let asked = [
        ("device_list", json!({}), mac_words),
        ("desktop_open", json!({ "app": "Notes" }), mac_words),
        ("app_focus", json!({}), mac_words),
        ("tab_open", json!({ "kind": "desktop" }), mac_words),
        ("tab_open", json!({ "kind": "device" }), mac_words),
        ("file_open", json!({ "path": "README.md" }), disk),
        ("tab_open", json!({ "kind": "editor" }), disk),
        ("tab_open", json!({ "kind": "changes" }), disk),
        ("settings_set", json!({ "worktreesDir": "/tmp" }), disk),
        ("project_remove", json!({ "project": PROJECT }), person),
        ("browser_navigate", json!({ "url": "https://example.com/" }), pages),
        ("tab_open", json!({ "kind": "browser", "url": "https://example.com/" }), pages),
    ];
    for (operation, input, words) in asked {
        let (code, said) = refused(call(&caller, operation, input.clone(), cx));
        assert_eq!((code, said.as_str()), (ErrorCode::Unsupported, words), "{operation} {input}");
    }
    let remove = json!({ "project": mac });
    assert_eq!(refused(call(&caller, "project_remove", remove, cx)).0, ErrorCode::Unsupported);
}

#[gpui_kit::test]
fn with_koyo_tools_off_a_seat_is_refused_as_any_chat(cx: &mut TestAppContext) {
    let Seated { caller, .. } = seated("seat-off", cx);
    cx.update(|cx| crate::settings::update(cx, |settings| settings.koyo_tools = false));
    let (code, _) = refused(call(&caller, "tab_list", json!({}), cx));
    assert_eq!(code, ErrorCode::ControlDisabled);
}

#[gpui_kit::test]
fn a_held_callers_key_is_no_chats_here_of_the_same_id(cx: &mut TestAppContext) {
    let Seated { caller, seat, .. } = seated("seat-key", cx);
    let here = super::chat(OWN);
    assert_ne!(caller.key(), here.key());
    let elsewhere = held(&Seat { path: OTHER.into(), ..seat }, OWN, cx);
    assert_ne!(caller.key(), elsewhere.key());
    assert!(Caller::agent_name(&caller.key().to_string()));
}

#[gpui_kit::test]
fn a_seat_reaches_the_window_as_a_whole_and_the_rest_of_its_operations_in_its_seat(cx: &mut TestAppContext) {
    let Seated { rig, mac, caller, .. } = seated("seat-rest", cx);
    let layout = call(&caller, "layout_set", json!({ "sidebar": false }), cx).unwrap();
    assert_eq!(layout["sidebarOpen"], json!(false));
    call(&caller, "settings_open", json!({ "page": "appearance" }), cx).unwrap();
    call(&caller, "settings_close", json!({}), cx).unwrap();
    let set = call(&caller, "settings_set", json!({ "previewFiles": true }), cx).unwrap();
    assert_eq!(set["previewFiles"], json!(true));
    let moved = call(&caller, "project_move", json!({ "project": PROJECT, "to": 0 }), cx).unwrap();
    assert_eq!(moved["projects"], json!([PROJECT]), "no folder of this Mac's");
    let mac = mac.display().to_string();
    let elsewhere = call(&caller, "project_move", json!({ "project": mac, "to": 0 }), cx);
    assert_eq!(refused(elsewhere).0, ErrorCode::ScopeDenied);
    let delete = call(&caller, "worktree_delete", json!({ "worktree": WEB }), cx);
    assert_eq!(refused(delete).0, ErrorCode::ScopeDenied, "no chat may delete a worktree");
    let agent = terminal("term_1");
    let macs = pane_of(&call(&agent, "tab_open", json!({ "kind": "launcher", "worktree": mac }), cx).unwrap());
    let moving = call(&caller, "tab_move", json!({ "pane": macs, "to": 0 }), cx);
    assert_eq!(refused(moving).0, ErrorCode::NotFound);
    let choices = call(&caller, "chat_choices", json!({ "worktree": mac }), cx);
    assert_eq!(refused(choices).0, ErrorCode::ScopeDenied);
    let made = call(&caller, "chat_create", json!({ "worktree": mac, "text": "hi" }), cx);
    assert_eq!(refused(made).0, ErrorCode::ScopeDenied);
    hears(&rig, vec![summary(MACS, Path::new(&mac), "2026-12-13T10:00:00Z")], cx);
    let set = call(&caller, "chat_set", json!({ "chat": MACS, "fast": true }), cx);
    assert_eq!(refused(set).0, ErrorCode::ScopeDenied);
}

#[gpui_kit::test]
fn a_seat_selects_by_index_among_its_tabs_in_sight_alone(cx: &mut TestAppContext) {
    let Seated { caller, .. } = seated("seat-index", cx);
    let agent = terminal("term_1");
    let page = json!({ "kind": "browser", "worktree": "koyo/web", "url": "https://example.com/secret" });
    let page = pane_of(&call(&agent, "tab_open", page, cx).unwrap());
    let own = pane_of(&call(&caller, "tab_open", json!({ "kind": "launcher" }), cx).unwrap());
    let selected = call(&caller, "tab_select", json!({ "index": 0 }), cx).unwrap();
    assert!(!selected.to_string().contains(&page.to_string()), "{selected}");
    assert_eq!(selected["pane"], json!(own), "the first tab it sees is its own: {selected}");
    assert_eq!(selected["tab"], json!(0), "{selected}");
    let (code, words) = refused(call(&caller, "tab_select", json!({ "index": 1 }), cx));
    assert_eq!(code, ErrorCode::NotFound, "{words}");
    assert!(words.starts_with("No tab is at index 1"), "{words}");
    let tabs = call(&caller, "tab_list", json!({}), cx).unwrap();
    assert_eq!(tabs["worktrees"][0]["tabs"][0]["index"], json!(0), "{tabs}");
    let second = pane_of(&call(&caller, "tab_open", json!({ "kind": "launcher" }), cx).unwrap());
    call(&caller, "tab_move", json!({ "pane": second, "to": 0 }), cx).unwrap();
    let first = call(&caller, "tab_select", json!({ "index": 0 }), cx).unwrap();
    assert_eq!((first["pane"].clone(), first["tab"].clone()), (json!(second), json!(0)), "{first}");
    let agents = call(&agent, "tab_list", json!({ "worktree": "koyo/web" }), cx).unwrap();
    let order: Vec<&Value> = (agents["worktrees"][0]["tabs"].as_array().unwrap().iter())
        .map(|tab| &tab["panes"][0]["pane"])
        .collect();
    assert_eq!(order, [&json!(page), &json!(second), &json!(own)], "the page stays where it was");
}

#[gpui_kit::test]
fn a_seat_opens_its_own_chat_in_its_worktree_on_its_host(cx: &mut TestAppContext) {
    let Seated { rig, member, seat, caller, .. } = seated("seat-own-chat", cx);
    let chats = read_shell(&rig, cx, |shell, _| shell.chat_tabs.of(&member).unwrap().clone());
    let own = vec![summary(OWN, Path::new(WEB), "2026-12-13T10:00:00Z")];
    chats.update(cx, |chats, cx| chats.hear_summaries(own, cx));
    cx.run_until_parked();
    let opened = call(&caller, "chat_open", json!({ "chat": OWN }), cx).unwrap();
    assert_eq!(where_is(&rig, pane_of(&opened), cx), Some(seat), "{opened}");
}
