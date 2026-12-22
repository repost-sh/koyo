//! Each worktree's layout: its tabs as the app of the Mac where its project lives lays them out
//! (`mac_among`). Of each Mac whose home is followed the phone follows every worktree's tabs at
//! once (`tab_list` with `all`, the person's own pages left out), each by the worktree's id. What a
//! Mac's app listed last is kept until it lists again, with a revision that moves as it changes:
//! while it can't be followed, its tabs stay as it listed them. Of a tab it keeps what the phone
//! reads (`LaidTab`): its pages, as the phone moves through them, which the app and the home read
//! as they're laid out here; not whether the Mac shows it, so a tab switched to on the Mac hands
//! nothing on.
//!
//! The home takes what each Mac listed with the rest of its host's answers (`home`), and hands
//! each worktree of the pool its layout from the same answers it makes the home of
//! (`Update::Layout`): its Mac's tabs of it, none where the Mac lists none; or none, its sessions
//! standing alone, where no Mac holds its project, or its Mac's app never answered. So a
//! session's screen and the home's rows are of one layout. What was handed on last is what says
//! which Mac lays out a worktree (`mac_of`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use koyo_app_api::ops::shared::{GroupedTerminal, PaneId, PaneInfo, PaneKind, PaneTree};
use koyo_app_api::ops::tab::{TabInfo, TabList, TabListInput, TabListOutput};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::WorktreeId;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::answered::Answered;
use crate::error::PhoneError;
use crate::follows::{Handed, Watching};
use crate::home::{self, Part};
use crate::macs;
use crate::shared::Shared;
use crate::update::Update;

/// A worktree's tabs as a Mac's app lays them out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// The Mac whose app holds them, which the pane operations are asked of.
    pub mac: DeviceId,
    /// The worktree's tabs, in order: each with its pane tree, the share each side of a split
    /// takes, and what each page holds.
    pub tabs: Vec<LaidTab>,
}

/// A tab of a worktree's layout as the phone reads it: how its panes are laid out; its pages, in
/// the order the Mac lists its panes, a terminal group's terminals each one in the group's order,
/// any other pane itself; and the page the person at the Mac is in, by its place among them, of a
/// terminal group the terminal it shows, which the phone opens the tab on; none while it's none of
/// them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaidTab {
    pub layout: PaneTree,
    pub pages: Vec<LaidPage>,
    pub current: Option<usize>,
}

/// A page of a tab as the phone moves through it: the pane it is, or is in, by its id; what it
/// shows; its title; of a terminal of a terminal group, the group's title; a page's address, a
/// viewer's file, a terminal's handle and a chat's id; and where its menu offers to move its
/// terminal; each that it hasn't left out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaidPage {
    pub pane: PaneId,
    pub kind: PaneKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves: Option<MoveTo>,
}

/// Where a page's menu offers to move its terminal (`PaneAct`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveTo {
    /// Out of its worktree's terminal group, into a tab of its own.
    NewTab,
    /// Out of a pane of its own, back in its worktree's terminal group.
    Group,
}

impl From<TabInfo> for LaidTab {
    fn from(tab: TabInfo) -> LaidTab {
        let shown = (tab.panes.iter().find(|pane| pane.pane == tab.current))
            .and_then(|pane| pane.terminal.clone());
        let pages: Vec<LaidPage> = tab.panes.into_iter().flat_map(pages).collect();
        let current = pages.iter().position(|page| {
            page.pane == tab.current && (page.group.is_none() || page.terminal == shown)
        });
        LaidTab {
            layout: tab.layout,
            pages,
            current,
        }
    }
}

/// The pages `pane` is: a terminal group's terminals, each to move into a tab of its own; any other
/// pane itself, a terminal in one of its own to move back in the group.
fn pages(pane: PaneInfo) -> Vec<LaidPage> {
    if pane.kind == PaneKind::TerminalGroup {
        let grouped = |terminal: GroupedTerminal| LaidPage {
            pane: pane.pane,
            kind: PaneKind::Terminal,
            title: terminal.title,
            group: Some(pane.title.clone()),
            url: None,
            file: None,
            terminal: Some(terminal.terminal),
            chat: None,
            moves: Some(MoveTo::NewTab),
        };
        return pane.terminals.into_iter().map(grouped).collect();
    }
    let own_terminal = pane.kind == PaneKind::Terminal && pane.terminal.is_some();
    vec![LaidPage {
        pane: pane.pane,
        kind: pane.kind,
        title: pane.title,
        group: None,
        url: pane.url,
        file: pane.file,
        terminal: pane.terminal,
        chat: pane.chat,
        moves: own_terminal.then_some(MoveTo::Group),
    }]
}

/// What each Mac's app lists, and each worktree's layout as last handed on.
#[derive(Default)]
pub struct Layouts {
    laid: Mutex<Laid>,
}

#[derive(Default)]
struct Laid {
    /// Each Mac's tabs of every worktree its app lists, as it listed them last.
    macs: Answered<Listed>,
    /// Each worktree's layout as last handed on, by its host and its id.
    said: HashMap<(DeviceId, WorktreeId), Option<Layout>>,
}

/// The tabs of every worktree a Mac's app lists, by the worktree's id.
pub type Listed = HashMap<WorktreeId, Vec<LaidTab>>;

/// Follows the tabs of every worktree of the Mac `mac`'s app.
pub fn watch(phone: &Arc<Shared>, mac: DeviceId) -> Result<Box<dyn Watching>, PhoneError> {
    let every = TabListInput {
        worktree: None,
        all: Some(true),
        persons: Some(false),
    };
    macs::watch::<TabList>(phone, mac, every, move |listed| tabs(mac, listed))
}

/// What the Mac `mac`'s app listing `listed` hands on: each worktree's tabs by its id.
fn tabs(mac: DeviceId, listed: TabListOutput) -> Handed {
    let listed = (listed.worktrees.into_iter())
        .map(|listed| {
            let tabs = listed.tabs.into_iter().map(LaidTab::from).collect();
            (WorktreeId(listed.worktree), tabs)
        })
        .collect();
    Handed::Tabs { mac, listed }
}

/// The Mac `mac`'s app lists `listed` now, as asked on its connection numbered `on`, in the session
/// with its app numbered `app`: the home is made again.
pub fn took(phone: &Shared, mac: DeviceId, listed: Listed, (on, app): (Option<u64>, u64)) {
    let changed = phone.layouts.laid.lock().macs.set(mac, listed);
    home::heard_on(phone, mac, Part::Tabs, on, app);
    if changed {
        phone.feed.changed();
    }
}

/// Forgets what the Mac `mac`'s app listed, and each layout handed on of its worktrees: it was
/// removed.
pub fn forget(shared: &Shared, mac: &DeviceId) {
    let mut laid = shared.layouts.laid.lock();
    laid.macs.remove(mac);
    laid.said.retain(|(host, _), layout| {
        host != mac && layout.as_ref().is_none_or(|layout| layout.mac != *mac)
    });
}

/// Takes what the Mac `mac`'s app listed last into `taken`, the home's, where it changed since:
/// the worktrees whose tabs changed, each taken in alone.
pub fn take(shared: &Shared, mac: DeviceId, taken: &mut Answered<Listed>) -> HashSet<WorktreeId> {
    let laid = shared.layouts.laid.lock();
    let (Some(listed), Some(revision)) = (laid.macs.get(&mac), laid.macs.revision(&mac)) else {
        return HashSet::new();
    };
    if taken.revision(&mac) == Some(revision) {
        return HashSet::new();
    }
    let mut changed = HashSet::new();
    taken.update(mac, revision, |was| {
        let gone: Vec<WorktreeId> = was
            .keys()
            .filter(|id| !listed.contains_key(*id))
            .cloned()
            .collect();
        for id in gone {
            was.remove(&id);
            changed.insert(id);
        }
        for (id, tabs) in listed {
            if was.get(id) != Some(tabs) {
                was.insert(id.clone(), tabs.clone());
                changed.insert(id.clone());
            }
        }
    });
    changed
}

/// The Mac whose app lays out the worktree `worktree`, current on `host`, as its layout was last
/// handed on: none while it isn't known or its sessions stand alone.
pub fn mac_of(phone: &Shared, host: DeviceId, worktree: &WorktreeId) -> Option<DeviceId> {
    let laid = phone.layouts.laid.lock();
    let said = laid.said.get(&(host, worktree.clone()))?;
    said.as_ref().map(|layout| layout.mac)
}

/// The layout of each worktree of `known`, by its host and its id, that isn't what was last
/// handed on of it, as the update that hands it on; what's handed on last of each is `known`'s
/// from now, and of no other when `every`, the layouts of every worktree of the pool's list.
pub fn hand_on(
    shared: &Shared,
    known: Vec<((DeviceId, WorktreeId), Option<Layout>)>,
    every: bool,
) -> Vec<Update> {
    let mut laid = shared.layouts.laid.lock();
    if every {
        laid.said
            .retain(|at, _| known.iter().any(|(listed, _)| listed == at));
    }
    let mut updates = Vec::new();
    for (at, layout) in known {
        if laid.said.get(&at) == Some(&layout) {
            continue;
        }
        updates.push(Update::Layout {
            host: at.0,
            worktree: at.1.clone(),
            layout: layout.clone(),
        });
        laid.said.insert(at, layout);
    }
    updates
}

/// The Mac whose app lays out a worktree current on `host`, whose project `holders` hold among
/// their projects, in the order of their keys, `macs` being the pool's Macs: the app of the Mac
/// where its project lives, `host` itself on a Mac; else, for a worktree on a server, the first
/// of `holders` that's a Mac.
pub fn mac_among(
    host: DeviceId,
    holders: &[DeviceId],
    macs: &HashSet<DeviceId>,
) -> Option<DeviceId> {
    if macs.contains(&host) {
        return Some(host);
    }
    holders.iter().copied().find(|holder| macs.contains(holder))
}

/// The tabs of the worktree `worktree`, on `host` and of a project `holders` hold, as the Mac that
/// lays it out lists them, `laid` giving what each Mac listed, each worktree's tabs by its id:
/// that Mac, and its tabs of the worktree, none where it lists none; none, its sessions standing
/// alone, with no Mac, or one whose app never answered.
pub fn arranged<'a, T: 'a>(
    laid: impl Fn(&DeviceId) -> Option<&'a HashMap<WorktreeId, Vec<T>>>,
    (host, holders): (DeviceId, &[DeviceId]),
    macs: &HashSet<DeviceId>,
    worktree: &WorktreeId,
) -> Option<(DeviceId, &'a [T])> {
    let mac = mac_among(host, holders, macs)?;
    let tabs = laid(&mac)?;
    Some((mac, tabs.get(worktree).map_or(&[][..], Vec::as_slice)))
}

#[cfg(test)]
mod tests;
