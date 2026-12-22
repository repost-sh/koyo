//! A Mac's layout as the phone reaches it through the Mac's gateway (`koyo.app.v1`), the Mac's
//! app a stand-in on the host's control folder (`mac`): the phone follows every worktree's tabs
//! of the Mac once its home is followed, and hands on a worktree's layout unasked, first once the app
//! answered and never as none before it, then as the Mac changes it; splits a pane with a
//! terminal it opened on the host's daemon, closes a pane, refused first for a chat at work,
//! brings it back, and moves a tab, each call heard by the app from the phone's own key; sees the
//! terminal it opened in a tab of its own once the Mac shows it so, and a terminal group's
//! terminals in the group's order, puts that terminal back in the group, and takes it out into a
//! tab of its own again. With the app gone the worktree's layout stays as the app said it last
//! while the host's other services answer, and what the app says once back comes; a host whose
//! gateway serves no app has it behind, as gRPC answers a package it hasn't, and its worktree
//! stands alone. A Mac's branch prefix and look are followed too.

use std::path::PathBuf;

use koyo_app_api::ops::shared::Edge;
use koyo_app_api::stand_in::Call;
use koyo_app_api::{Details, ErrorCode, Look};
use koyo_gateway_control::DeviceId;
use koyo_host::daemons::Machine;
use koyo_phone::{
    Answer, Layout, MoveTo, PaneAct, PaneWith, PhoneError, Request, Service, ServiceState,
    State, Themed, Update,
};
use koyo_rpc::Caller;
use koyo_term_control::Handle;
use koyo_workspace_control::{Prefix, WorktreeId};
use serde_json::json;

use super::host::Host;
use super::look::LOOK;
use super::mac::{AT_WORK, MacApp};
use super::{TestPhone, WAIT, homes, stands, started, started_as};

/// The host's project `koyo`, made now, and the id of its main checkout, once the home the
/// phone follows has it.
pub fn main_checkout(phone: &TestPhone, host: &Host, device: DeviceId) -> (PathBuf, WorktreeId) {
    let project = host.project("koyo").unwrap();
    phone.phone().request(Request::Home { host: device }).unwrap();
    let id = phone.until("the project listed", |update| {
        let worktree = homes::at(homes::of(update)?, &project)?;
        Some(worktree.worktree.checkout.id.clone())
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
        layout.is_some_and(|layout| layout.tabs[0].pages.iter().any(|shown| shown.pane == pane))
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
    let mac = MacApp::start(&alpha.data(), &project, &worktree).unwrap();
    let me = Caller::Device(phone.phone().device().to_string());
    let followed = (host, &worktree);

    let first = layout_where(&phone, followed, "the layout", |layout| layout.is_some()).unwrap();
    let panes = |tab: &koyo_phone::LaidTab| -> Vec<u64> {
        tab.pages.iter().map(|page| page.pane).collect()
    };
    assert_eq!(first.mac, host);
    assert_eq!(first.tabs.iter().map(panes).collect::<Vec<_>>(), [vec![1, 2], vec![3]]);
    assert_eq!(first.tabs[0].pages[1].chat.as_deref(), Some("thread-1"));
    let read = answered(&mac, "tab_list");
    let every = json!({ "all": true, "persons": false });
    assert_eq!((read.input, read.caller), (every, me.clone()));

    mac.split_here();
    let three = |layout: Option<&Layout>| layout.is_some_and(|layout| layout.tabs[0].pages.len() == 3);
    let split = layout_where(&phone, followed, "the Mac's split", three).unwrap();
    assert_eq!(split.tabs[0].pages[2].terminal.as_deref(), Some("term_mac"));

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
    let either = [answered(&mac, "tab_open"), answered(&mac, "tab_open")];
    let (heard, revealed) = (either.iter()).partition::<Vec<_>, _>(|call| call.input["split"].is_object());
    assert_eq!(revealed.len(), 1, "the terminal it opened, shown there, before the split or after");
    assert_eq!(heard[0].caller, me, "the Mac heard the phone itself");
    let told = json!({
        "kind": "terminal", "terminal": terminal.handle.0, "split": { "pane": 1, "edge": "right" },
    });
    assert_eq!(heard[0].input, told, "beside the pane, out of the Mac's sight");
    let shows = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| layout.tabs[0].pages.iter().any(|page| page.pane == placed.pane))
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
        layout.is_some_and(|layout| layout.tabs[0].pages.iter().any(|page| page.pane == 3))
    };
    layout_where(&phone, followed, "the tab moved", first_is_three);

    mac.show_first(&terminal.handle.0);
    let shown_first = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| {
            layout.tabs[0].pages[0].terminal == Some(terminal.handle.0.clone())
        })
    };
    layout_where(&phone, followed, "the Mac's new tab", shown_first);

    mac.show_group();
    let group = |layout: Option<&Layout>| -> Option<Vec<String>> {
        let grouped: Vec<String> = (layout?.tabs.iter().flat_map(|tab| &tab.pages))
            .filter(|page| page.group.is_some())
            .map(|page| page.title.clone())
            .collect();
        (!grouped.is_empty()).then_some(grouped)
    };
    let grouped = layout_where(&phone, followed, "the Mac's group", |layout| group(layout).is_some());
    assert_eq!(group(grouped.as_ref()).unwrap(), ["zsh", "web", "tests"], "in the group's order");

    let attached = attaches(&phone, &mac, followed, &grouped.unwrap(), &terminal.handle.0);
    detaches(&phone, &mac, followed, attached, &terminal.handle.0);
}

/// The phone puts the terminal `handle`, which `layout`, `followed`'s, shows in a pane of its
/// own, back in the worktree's terminal group, as the Mac hears from the phone itself: answered
/// with the group's pane, which then holds it. The layout then, and the group's pane.
fn attaches(
    phone: &TestPhone,
    mac: &MacApp,
    followed: (DeviceId, &WorktreeId),
    layout: &Layout,
    handle: &str,
) -> (Layout, u64) {
    let pages = || layout.tabs.iter().flat_map(|tab| &tab.pages);
    let own = pages().find(|page| page.terminal.as_deref() == Some(handle)).unwrap();
    assert_eq!(own.moves, Some(MoveTo::Group));
    let own = own.pane;
    let group = pages().find(|page| page.group.is_some()).unwrap().pane;
    let attaching = Request::Pane {
        host: followed.0,
        act: PaneAct::Attach { pane: own },
    };
    let Answer::Pane(placed) = ask(phone, attaching) else {
        panic!("nothing attached");
    };
    assert_eq!(placed.pane, group, "answered with the group");
    let heard = answered(mac, "pane_attach");
    let me = Caller::Device(phone.phone().device().to_string());
    assert_eq!((heard.input, heard.caller), (json!({ "pane": own }), me));
    let shown = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| {
            (layout.tabs.iter().flat_map(|tab| &tab.pages))
                .any(|page| page.pane == group && page.terminal.as_deref() == Some(handle))
        })
    };
    let attached = layout_where(phone, followed, "the terminal in its group", shown);
    (attached.unwrap(), group)
}

/// The phone takes the terminal `handle` out of the worktree's terminal group, `group`, the pane
/// of `attached`, `followed`'s layout, as the Mac hears from the phone itself: answered with its
/// new pane, in a tab of its own right after the group's, which the layout then shows. One the
/// group doesn't hold is refused.
fn detaches(
    phone: &TestPhone,
    mac: &MacApp,
    followed: (DeviceId, &WorktreeId),
    (attached, group): (Layout, u64),
    handle: &str,
) {
    let detaching = |terminal: &str| Request::Pane {
        host: followed.0,
        act: PaneAct::Detach {
            pane: group,
            terminal: Handle(terminal.to_owned()),
        },
    };
    let Err(PhoneError::App(refused)) = phone.phone().request(detaching("term_none")) else {
        panic!("a terminal the group doesn't hold went into a tab of its own");
    };
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    answered(mac, "pane_detach");
    let Answer::Pane(placed) = ask(phone, detaching(handle)) else {
        panic!("nothing detached");
    };
    let at = (attached.tabs.iter())
        .position(|tab| tab.pages.iter().any(|page| page.pane == group))
        .unwrap();
    assert_eq!(placed.tab as usize, at + 1, "right after the group's tab");
    let heard = answered(mac, "pane_detach");
    let me = Caller::Device(phone.phone().device().to_string());
    let input = json!({ "pane": group, "terminal": handle });
    assert_eq!((heard.input, heard.caller), (input, me));
    let own = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| {
            let tab = layout.tabs.get(at + 1);
            tab.is_some_and(|tab| {
                tab.pages.iter().any(|page| {
                    (page.pane, page.moves, page.terminal.as_deref())
                        == (placed.pane, Some(MoveTo::Group), Some(handle))
                })
            })
        })
    };
    layout_where(phone, followed, "the terminal in a tab of its own", own);
}

#[test]
fn a_worktrees_layout_comes_unasked_from_its_macs_answer_and_never_as_none_before_it() {
    let alpha = started("alpha");
    let project = alpha.project("koyo").unwrap();
    let worktree = alpha.checkout(&project).unwrap();
    let _mac = MacApp::start(&alpha.data(), &project, &worktree).unwrap();
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    assert_eq!(ask(&phone, Request::Home { host }), Answer::Done);
    let first = layout_where(&phone, (host, &worktree), "the main checkout's layout", |_| true);
    let Some(first) = first else {
        panic!("the main checkout stood alone before its Mac's app answered");
    };
    assert_eq!((first.mac, first.tabs.len()), (host, 2));
}

#[test]
fn with_the_macs_app_gone_its_layout_stays_as_it_said_it_and_what_it_says_once_back_comes() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let (project, worktree) = main_checkout(&phone, &alpha, host);
    let mac = MacApp::start(&alpha.data(), &project, &worktree).unwrap();
    let followed = (host, &worktree);
    layout_where(&phone, followed, "the layout", |layout| layout.is_some());

    drop(mac);
    phone.until("the app offline", |update| match update {
        Update::Layout { layout: None, .. } => panic!("the layout was dropped with the app"),
        Update::State(state) => {
            (stands(state, host, Service::App) == Some(ServiceState::Offline)).then_some(())
        }
        _ => None,
    });
    assert_eq!(ask(&phone, Request::Home { host }), Answer::Done, "the rest answers alone");

    let mac = MacApp::start(&alpha.data(), &project, &worktree).unwrap();
    mac.show_group();
    layout_where(
        &phone,
        followed,
        "the tab the app opened once back",
        |layout| layout.is_some_and(|layout| layout.tabs.len() == 3),
    );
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
    let worktree = server.checkout(&server.project("koyo").unwrap()).unwrap();
    assert_eq!(ask(&phone, Request::Home { host }), Answer::Done);
    let alone = |layout: Option<&Layout>| layout.is_none();
    layout_where(&phone, (host, &worktree), "the checkout standing alone", alone);
}

#[test]
fn a_macs_branch_prefix_and_look_are_followed() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let project = alpha.root().join("koyo");
    let worktree = WorktreeId("w".to_owned());
    let mac = MacApp::start(&alpha.data(), &project, &worktree).unwrap();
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
        Update::Look { host: of, look } if *of == host => Some(**look),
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
        Update::Look { host: of, look } if *of == host && **look == Themed::from(picked) => Some(()),
        _ => None,
    });
    let Answer::Themes(themes) = ask(&phone, Request::Themes {}) else {
        panic!("the themes weren't listed");
    };
    assert_eq!(themes.iter().filter(|theme| theme.dark).count(), 82);
    assert!(themes.iter().any(|theme| theme.id == "nord-default" && theme.name == "Nord"));
    let nord = Request::PickTheme {
        host,
        theme: "nord-default".to_owned(),
    };
    assert_eq!(ask(&phone, nord), Answer::Done);
    phone.until("the theme picked on the phone", |update| match update {
        Update::Look { host: of, look } if *of == host && look.dark.colors == theme("nord-default") => Some(()),
        _ => None,
    });
    let unknown = Request::PickTheme {
        host,
        theme: "no-such-theme".to_owned(),
    };
    assert!(matches!(phone.phone().request(unknown), Err(PhoneError::Request(_))));
}

