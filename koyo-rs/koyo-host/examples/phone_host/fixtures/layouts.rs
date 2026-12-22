//! A Mac's layout through the phone (`phone_host fixtures`): the main checkout's tabs as the
//! Mac's app lays them out, handed on unasked once the app runs, then split with a terminal the
//! phone opens, a pane closed and brought back, a tab moved, a close refused for a chat at work,
//! a tab of a chat beside a terminal group opened on the Mac; the home in the Mac's spaces, the
//! project in the first; and the Mac's branch prefix and look.

use std::path::Path;

use koyo_app_api::ops::shared::Edge;
use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::{Answer, Layout, PaneAct, PaneWith, PhoneError, Request, Update};
use koyo_workspace_control::{Key, WorktreeId};

use super::{Recorder, put};
use crate::homes;
use crate::host::{Failed, Host};
use crate::mac::MacApp;
use crate::settings::sidebar;

/// Captures the layout of the main checkout `worktree` of `project`, known by `key`, on `host`,
/// the Mac `on`, and its settings, look and spaces: the errors it meets, for the list of every
/// error.
pub fn capture(
    on: &Host,
    phone: &Recorder,
    out: &Path,
    host: DeviceId,
    (project, worktree, key): (&Path, &WorktreeId, &Key),
) -> Result<Vec<Result<Answer, PhoneError>>, Failed> {
    let mac = MacApp::start(&on.data(), project, worktree)?;
    let layout = |what: &str, holds: &dyn Fn(Option<&Layout>) -> bool| {
        phone.until(what, |update| match update {
            Update::Layout {
                host: of,
                worktree: which,
                layout,
            } if (*of, which) == (host, worktree) && holds(layout.as_ref()) => Some(update.clone()),
            _ => None,
        })
    };
    let panes = |count: usize| {
        move |layout: Option<&Layout>| layout.is_some_and(|layout| layout.tabs[0].pages.len() == count)
    };
    put(out, "update-layout.json", serde_json::to_vec(&layout("the layout", &panes(2))?)?)?;
    let opened = phone.ask(Request::OpenTerminal {
        host,
        worktree: project.to_owned(),
    })?;
    let Answer::Terminal(terminal) = opened else {
        return Err(format!("a new terminal was answered {opened:?}").into());
    };
    let pane = |act| Request::Pane { host, act };
    let split = phone.ask(pane(PaneAct::Split {
        pane: 1,
        edge: Edge::Right,
        with: PaneWith::Terminal(terminal.handle),
    }));
    put(out, "answer-pane.json", outcome(&split).into_bytes())?;
    let Ok(Answer::Pane(placed)) = split else {
        return Err(format!("a split was answered {split:?}").into());
    };
    put(out, "update-layout-split.json", serde_json::to_vec(&layout("the split", &panes(3))?)?)?;
    let at_work = phone.ask(pane(PaneAct::Close {
        pane: 2,
        discard: false,
    }));
    let closed = phone.ask(pane(PaneAct::Close {
        pane: placed.pane,
        discard: false,
    }));
    put(out, "answer-pane-closed.json", outcome(&closed).into_bytes())?;
    put(out, "answer-themes.json", outcome(&phone.ask(Request::Themes {})).into_bytes())?;
    phone.ask(pane(PaneAct::MoveTab { pane: 3, to: 0 }))?;
    mac.show_group();
    let grouped = |layout: Option<&Layout>| {
        layout.is_some_and(|layout| {
            (layout.tabs.iter().flat_map(|tab| &tab.pages)).any(|page| page.group.is_some())
        })
    };
    put(out, "update-layout-group.json", serde_json::to_vec(&layout("the group", &grouped)?)?)?;
    mac.lists(sidebar(project, worktree, key));
    let spaced = phone.until("the home in the Mac's spaces", |update| {
        let home = homes::of(update)?;
        let names: Vec<_> = home.spaces.iter().map(|space| space.name.as_deref()).collect();
        (names == [Some("Work"), Some("Side")]).then(|| update.clone())
    })?;
    put(out, "update-home-spaces.json", serde_json::to_vec(&spaced)?)?;
    for (asked, name) in [
        (Request::Settings { host }, "update-settings.json"),
        (Request::Look { host }, "update-look.json"),
        (Request::Accounts { host }, "update-accounts.json"),
    ] {
        phone.ask(asked)?;
        let said = phone.until(name, |update| match update {
            Update::Settings {
                branch_prefix: Some(_),
                ..
            }
            | Update::Look { .. }
            | Update::Accounts { .. } => Some(update.clone()),
            _ => None,
        })?;
        put(out, name, serde_json::to_vec(&said)?)?;
    }
    Ok(vec![at_work])
}
