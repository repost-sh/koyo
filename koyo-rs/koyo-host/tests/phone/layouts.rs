//! A Mac's layout as the phone reaches it through the Mac's gateway (`koyo.app.v1`), the Mac's
//! app a stand-in on the host's control folder (`mac`): the phone follows a worktree's tabs, the
//! state now and then the Mac's own change; splits a pane with a terminal it opened on the host's
//! daemon, closes a pane, refused first for a chat at work, brings it back, and moves a tab,
//! each call heard by the app from the phone's own key; and sees the terminal it opened in a tab
//! of its own once the Mac shows it so. With the app gone the worktree's
//! sessions stand alone while the host's other services answer, and the layout comes back with
//! the app; a host whose gateway serves no app has it behind, as gRPC answers a package it hasn't.
//! A Mac's branch prefix, look and spaces are followed too.

use std::path::PathBuf;

use koyo_app_api::ops::shared::Edge;
use koyo_app_api::stand_in::Call;
use koyo_app_api::{Details, ErrorCode, Look};
use koyo_gateway_control::DeviceId;
use koyo_host::daemons::Machine;
use koyo_phone::{
    Answer, Layout, PaneAct, PaneWith, PhoneError, Request, Themed, Service, ServiceState, State, Update,
};
use koyo_rpc::Caller;
use koyo_workspace_control::{Key, Prefix, WorktreeId};
use serde_json::json;

use super::host::Host;
use super::look::LOOK;
use super::mac::{AT_WORK, MacApp, sidebar};
use super::{TestPhone, WAIT, started, started_as, stands};

/// The host's project `koyo`, made now, and the id of its main checkout, once the pool's list
/// the phone follows has it.
pub fn main_checkout(phone: &TestPhone, host: &Host, device: DeviceId) -> (PathBuf, WorktreeId) {
    let project = host.project("koyo").unwrap();
    phone.phone().request(Request::Projects { host: device }).unwrap();
    let id = phone.until("the project listed", |update| match update {
        Update::Projects(projects) => (projects.iter().flat_map(|project| &project.worktrees))
            .find(|worktree| worktree.checkout.path == project)
            .map(|worktree| worktree.checkout.id.clone()),
        _ => None,
    });
    (project, id)
}

/// The layout of `worktree` on `host` the phone hands on next where `holds` holds.
pub fn layout_where(
    phone: &TestPhone,
    (host, worktree): (DeviceId, &WorktreeId),
    what: &str,
    holds: impl Fn(Option<&Layout>) -> bool,
) -> Option<Layout> {
    phone.until(what, |update| match update {
        Update::Layout {
            host: of,
            worktree: which,
            layout,
        } if *of == host && which == worktree && holds(layout.as_ref()) => Some(layout.clone()),
        _ => None,
    })
}

/// The next call of `operation` `mac` answered.
fn answered(mac: &MacApp, operation: &str) -> Call {
    (mac.answered(operation, WAIT)).unwrap_or_else(|| panic!("the Mac answered no {operation}"))
}

/// What the phone is answered `request`.
fn ask(phone: &TestPhone, request: Request) -> Answer {
    phone.phone().request(request).unwrap()
}

/// The phone closes the chat at work in `followed`'s layout, refused unasked, then the pane
/// `pane`, and brings it back where it was.
fn closes_and_brings_back(
    phone: &TestPhone,
    mac: &MacApp,
    followed: (DeviceId, &WorktreeId),
    pane: u64,
) {
    let host = followed.0;
    let shows = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| layout.tabs[0].panes.iter().any(|shown| shown.pane == pane))
    };
    let at_work = Request::Pane {
        host,
        act: PaneAct::Close {
            pane: 2,
            discard: false,
        },
    };
    let Err(PhoneError::App(refused)) = phone.phone().request(at_work) else {
        panic!("a chat at work closed unasked");
    };
    let chats = Details::Chats {
        chats: vec![AT_WORK.to_owned()],
    };
    assert_eq!((refused.code, refused.details), (ErrorCode::ChatAtWork, Some(chats)));
    let closing = Request::Pane {
        host,
        act: PaneAct::Close {
            pane,
            discard: false,
        },
    };
    let Answer::Closed(closed) = ask(phone, closing) else {
        panic!("nothing closed");
    };
    layout_where(phone, followed, "the pane closed", |layout| !shows(layout));
    let reopen = serde_json::to_value(&closed).unwrap()["reopen"].as_u64().unwrap();
    let reopening = Request::Pane {
        host,
        act: PaneAct::Reopen { closed: reopen },
    };
    let Answer::Pane(back) = ask(phone, reopening) else {
        panic!("nothing brought back");
    };
    assert_eq!(back.pane, pane);
    assert_eq!(answered(mac, "tab_reopen").input["closed"], json!(reopen));
    layout_where(phone, followed, "the pane back", shows);
}

#[test]
fn the_phone_follows_a_macs_layout_and_changes_it_there() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let (project, worktree) = main_checkout(&phone, &alpha, host);
    let mac = MacApp::start(&alpha.data(), &project).unwrap();
    let me = Caller::Device(phone.phone().device().to_string());
    let followed = (host, &worktree);

    let asked = Request::Layout {
        host,
        worktree: worktree.clone(),
    };
    assert_eq!(ask(&phone, asked), Answer::Done);
    let first = layout_where(&phone, followed, "the layout", |layout| layout.is_some()).unwrap();
    let panes = |tab: &koyo_app_api::ops::tab::TabInfo| -> Vec<u64> {
        tab.panes.iter().map(|pane| pane.pane).collect()
    };
    assert_eq!(first.mac, host);
    assert_eq!(first.tabs.iter().map(panes).collect::<Vec<_>>(), [vec![1, 2], vec![3]]);
    assert_eq!(first.tabs[0].panes[1].chat.as_deref(), Some("thread-1"));
    let read = answered(&mac, "tab_list");
    assert_eq!((read.input["worktree"].clone(), read.caller), (json!(worktree.0), me.clone()));

    mac.split_here();
    let three = |layout: Option<&Layout>| layout.is_some_and(|layout| layout.tabs[0].panes.len() == 3);
    let split = layout_where(&phone, followed, "the Mac's split", three).unwrap();
    assert_eq!(split.tabs[0].panes[2].terminal.as_deref(), Some("term_mac"));

    let opened = Request::OpenTerminal {
        host,
        worktree: project,
    };
    let Answer::Terminal(terminal) = ask(&phone, opened) else {
        panic!("no terminal opened");
    };
    let with = PaneWith::Terminal(terminal.handle.clone());
    let splitting = Request::Pane {
        host,
        act: PaneAct::Split {
            pane: 1,
            edge: Edge::Right,
            with,
        },
    };
    let Answer::Pane(placed) = ask(&phone, splitting) else {
        panic!("no pane placed");
    };
    let heard = answered(&mac, "pane_split");
    assert_eq!(heard.caller, me, "the Mac heard the phone itself");
    let told = (heard.input["kind"].clone(), heard.input["terminal"].clone(), heard.input["select"].clone());
    assert_eq!(told, (json!("terminal"), json!(terminal.handle.0), json!(false)));
    let shows = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| layout.tabs[0].panes.iter().any(|pane| pane.pane == placed.pane))
    };
    layout_where(&phone, followed, "the phone's split", shows);

    closes_and_brings_back(&phone, &mac, followed, placed.pane);

    let moving = Request::Pane {
        host,
        act: PaneAct::MoveTab { pane: 3, to: 0 },
    };
    let Answer::Pane(moved) = ask(&phone, moving) else {
        panic!("no tab moved");
    };
    assert_eq!((moved.pane, moved.tab), (3, 0));
    let first_is_three = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| layout.tabs[0].panes.iter().any(|pane| pane.pane == 3))
    };
    layout_where(&phone, followed, "the tab moved", first_is_three);

    mac.show_first(&terminal.handle.0);
    let shown_first = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| {
            layout.tabs[0].panes[0].terminal == Some(terminal.handle.0.clone())
        })
    };
    layout_where(&phone, followed, "the Mac's new tab", shown_first);
}

#[test]
fn with_the_macs_app_gone_its_sessions_stand_alone_and_its_layout_comes_back() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let (project, worktree) = main_checkout(&phone, &alpha, host);
    let mac = MacApp::start(&alpha.data(), &project).unwrap();
    let followed = (host, &worktree);
    let asked = Request::Layout {
        host,
        worktree: worktree.clone(),
    };
    ask(&phone, asked);
    layout_where(&phone, followed, "the layout", |layout| layout.is_some());

    drop(mac);
    layout_where(&phone, followed, "no layout", |layout| layout.is_none());
    phone.until_state("the app offline", |state| {
        stands(state, host, Service::App) == Some(ServiceState::Offline)
    });
    let listed = Request::Terminals { host };
    assert!(matches!(ask(&phone, listed), Answer::Terminals(_)), "the terminals answer alone");

    let _mac = MacApp::start(&alpha.data(), &project).unwrap();
    layout_where(&phone, followed, "the layout back", |layout| layout.is_some());
}

#[test]
fn a_host_that_serves_no_app_has_it_behind_and_its_sessions_stand_alone() {
    let server = started_as("server", Machine::Server);
    let phone = TestPhone::new();
    phone.join(&server);
    let host = server.device().unwrap();
    assert_eq!(ask(&phone, Request::Settings { host }), Answer::Done);
    phone.until("no settings", |update| match update {
        Update::Settings {
            host: of,
            branch_prefix: None,
            themes: None,
        } if *of == host => Some(()),
        _ => None,
    });
    let state = phone.phone().state();
    let State::Member { devices, .. } = &state else {
        panic!("the phone left the pool: {state:?}");
    };
    let build = (devices.iter().find(|device| device.key == host))
        .map(|device| device.build.clone())
        .unwrap();
    let unserved = stands(&state, host, Service::App);
    assert_eq!(unserved, Some(ServiceState::Behind { build }), "found so as it was asked");
    let listed = Request::Terminals { host };
    assert!(matches!(ask(&phone, listed), Answer::Terminals(_)));
}

#[test]
fn a_macs_branch_prefix_look_and_spaces_are_followed() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let project = alpha.root().join("koyo");
    let mac = MacApp::start(&alpha.data(), &project).unwrap();
    assert_eq!(ask(&phone, Request::Settings { host }), Answer::Done);
    let prefix = phone.until("the branch prefix", |update| match update {
        Update::Settings {
            host: of,
            branch_prefix: Some(prefix),
            ..
        } if *of == host => Some(prefix.clone()),
        _ => None,
    });
    let me = Prefix::Custom {
        prefix: "me".to_owned(),
    };
    assert_eq!(prefix, me);
    assert_eq!(ask(&phone, Request::Look { host }), Answer::Done);
    let look = phone.until("the look", |update| match update {
        Update::Look {
            host: of,
            look: Some(look),
        } if *of == host => Some(**look),
        _ => None,
    });
    assert_eq!(look, Themed::from(LOOK));
    mac.pick_themes("dracula-default", "github-light").unwrap();
    let theme = |id| koyo_themes::Theme::find(id).unwrap().colors;
    let picked = Look {
        dark: theme("dracula-default"),
        light: theme("github-light"),
    };
    phone.until("the theme picked on the Mac", |update| match update {
        Update::Look {
            host: of,
            look: Some(look),
        } if *of == host && **look == Themed::from(picked) => Some(()),
        _ => None,
    });
    let Answer::Themes(themes) = ask(&phone, Request::Themes {}) else {
        panic!("the themes weren't listed");
    };
    assert_eq!(themes.iter().filter(|theme| theme.dark).count(), 78);
    assert!(themes.iter().any(|theme| theme.id == "nord-default" && theme.name == "Nord"));
    let nord = Request::PickTheme {
        host,
        theme: "nord-default".to_owned(),
    };
    assert_eq!(ask(&phone, nord), Answer::Done);
    phone.until("the theme picked on the phone", |update| match update {
        Update::Look {
            host: of,
            look: Some(look),
        } if *of == host && look.dark.colors == theme("nord-default") => Some(()),
        _ => None,
    });
    let unknown = Request::PickTheme {
        host,
        theme: "no-such-theme".to_owned(),
    };
    assert!(matches!(phone.phone().request(unknown), Err(PhoneError::Request(_))));
    let (worktree, key) = (WorktreeId("w".to_owned()), Key::Minted { id: "k".to_owned() });
    mac.lists(sidebar(&project, &worktree, &key));
    assert_eq!(ask(&phone, Request::Sidebar { host }), Answer::Done);
    let spaces = phone.until("the spaces", |update| match update {
        Update::Sidebar {
            host: of,
            sidebar: Some(sidebar),
        } if *of == host => Some(sidebar.clone()),
        _ => None,
    });
    let names: Vec<&str> = spaces.spaces.iter().map(|space| space.name.as_str()).collect();
    assert_eq!((names, spaces.shown), (vec!["Work", "Side"], 1));
    assert_eq!(spaces.spaces[0].projects[0].key, key);
    assert_eq!(spaces.spaces[0].projects[0].worktrees, [worktree]);
}

