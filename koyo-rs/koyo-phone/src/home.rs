//! The home as the phone shows it: one tree the core makes of all it follows (`tree`), from the
//! spaces of a Mac's sidebar down to each session of each worktree, as the app draws it, so the app
//! puts nothing of it together itself. The spaces in the order their marks show, each with its
//! projects in the sidebar's order; each project with its worktrees in the sidebar's order, each
//! on the host it's current on; each worktree with its rows as the Mac's sidebar lists its tabs, a
//! tab of several pages or a terminal group on one row and every other session on a row of its
//! own (`rows`); each row with its sessions as their hosts list them; and each host of the home with
//! its sessions in none of its worktrees, which no row lists. Hosts are named by their keys: how
//! each stands is the pool's state, which the app is handed apart.
//!
//! It's made of what each host answered last of each part (`settled`): its projects and their
//! worktrees, its chats, its terminals, and of a Mac its tabs and its spaces, taken whole on the
//! connection up to it now (`taken`), and kept, whatever happens to the host or its services, until
//! it answers again. So a Mac whose app quits, or that sleeps, leaves the home as it was, and a host
//! that comes back replaces all it said at once. Only a host the home took nothing of yet holds it
//! back, while it's being called or still answering: the app never draws a home some of whose
//! parts are still to come, projects before the spaces they're in, sessions before the tabs
//! they're in. Each worktree's layout is handed on from the same answers, before the home it's
//! of (`layouts`), and the answers are kept in the phone's folder once the home is handed on and
//! its changes gathered (`kept`), so the phone starts from them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use koyo_app_api::ops::shared::{PaneId, PaneTree};
use koyo_chat_api::activity::Activity;
use koyo_pool_api::DeviceId;
use koyo_workspace_api::Key;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::follows::{self, Followed};
use crate::layouts::LaidPage;
use crate::projects::{Project, Worktree};
use crate::shared::Shared;
use crate::state::{DeviceState, State};
use crate::update::{ListedTerminal, ListedThread, Update};

mod kept;
mod rows;
mod settled;
mod taken;
mod tree;

pub use kept::{Writer, forget_kept, load, write_on};
pub use settled::{Heard, Part};

/// The home: the host the person picked, which it's listed for, or every host; the spaces its
/// projects are listed in; and its hosts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub picked: Option<DeviceId>,
    pub spaces: Vec<HomeSpace>,
    pub hosts: Vec<HomeHost>,
}

impl Home {
    /// Each project it lists, space by space, each once: a project a Mac lists in two spaces is in
    /// the first.
    pub fn projects(&self) -> impl Iterator<Item = &HomeProject> {
        let mut seen = HashSet::new();
        (self.spaces.iter().flat_map(|space| &space.projects))
            .filter(move |project| seen.insert(&project.key))
    }

    /// Each worktree it lists, project by project, each once.
    pub fn worktrees(&self) -> impl Iterator<Item = &HomeWorktree> {
        self.projects().flat_map(|project| &project.worktrees)
    }
}

/// A host of the home, by its key: whether the home holds what it answered of its chats, and of
/// its terminals, which it doesn't while the host never answered, when what it has of them isn't
/// known; and its sessions open in none of the home's worktrees, which no row lists, a chat a tab
/// shows working in no worktree, a terminal of none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeHost {
    pub key: DeviceId,
    pub chats_heard: bool,
    pub terminals_heard: bool,
    pub loose: Vec<HomeSession>,
}

/// A space of the home: one of a Mac's sidebar, by its id and its name, whether the Mac shows it,
/// and its projects in the order its sidebar lists them, those no space holds after those of the
/// space the Mac shows; with no Mac's spaces known, the one space of every project, in the pool's
/// order, which has neither id nor name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeSpace {
    pub id: Option<u64>,
    pub name: Option<String>,
    pub shown: bool,
    pub projects: Vec<HomeProject>,
}

/// A project of the home: its key and its name; and its worktrees, every one the pool's list has
/// on a host of the pool, which a session or a worktree is made in, in the order the Mac's sidebar
/// lists them, those it doesn't after, in the pool's order, each with its rows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeProject {
    pub key: Key,
    pub name: String,
    pub worktrees: Vec<HomeWorktree>,
}

impl HomeProject {
    /// The project it lists, with its worktrees, as the pool's list has it.
    pub fn project(&self) -> Project {
        Project {
            key: self.key.clone(),
            name: self.name.clone(),
            worktrees: (self.worktrees.iter()).map(|listed| listed.worktree.clone()).collect(),
        }
    }
}

/// A worktree of the home: the worktree, on the host it's current on, its rows, and what goes on in
/// its chats no tab shows, which no row says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeWorktree {
    pub worktree: Worktree,
    pub rows: Vec<HomeRow>,
    pub untold: Activity,
}

/// A row of a worktree's card: a tab of the Mac's layout of it with several pages, a split or a
/// terminal group, or both; or a session on a row of its own, alone in its tab, in no tab of the
/// Mac's, or of a worktree whose sessions stand alone, with the move its menu offers of a terminal
/// alone in its tab, in a pane of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HomeRow {
    Tab(HomeTab),
    Session {
        session: HomeSession,
        to_group: Option<ToGroup>,
    },
}

/// A tab of a Mac's layout on a row of its own: the Mac, which its operations are asked of; its
/// place among the worktree's tabs, from 0, and how many there are; its pages as the home draws
/// them (`TabShape`); the sessions it shows, in its order, each in the first tab that shows it;
/// and of a terminal group alone, the group's title, which the Mac's sidebar names it by. Which
/// of its pages the Mac shows is the worktree's layout's, which a row opens the tab on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeTab {
    pub mac: DeviceId,
    pub place: usize,
    pub tabs: usize,
    pub tab: TabShape,
    pub sessions: Vec<HomeSession>,
    pub group: Option<String>,
}

/// A tab of a Mac's layout as the home draws it: how its panes are laid out, and its pages, as the
/// layout has them (`LaidTab`); what changes as a page is used left out, the page the person at
/// the Mac is in, the pages' titles, a page's address and a viewer's file, so the home isn't made
/// again as they change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabShape {
    pub layout: PaneTree,
    pub pages: Vec<LaidPage>,
}

/// The move a row offers of a terminal a Mac shows alone in its tab, in a pane of its own: back in
/// its worktree's terminal group. The Mac it's asked of, the pane, and the terminal, by its handle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToGroup {
    pub mac: DeviceId,
    pub pane: PaneId,
    pub terminal: String,
}

/// A session open on a host, as its host lists it: a chat a tab shows, or a terminal; shared with
/// the host's list, so a home made again as one changes copies none of the others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HomeSession {
    Chat {
        host: DeviceId,
        thread: Arc<ListedThread>,
    },
    Terminal {
        host: DeviceId,
        terminal: Arc<ListedTerminal>,
    },
}

/// What the home keeps of its own: the connection each part of each host was last heard on, the
/// host the person picked on it, what it took of each host, and what keeps that in the phone's
/// folder.
#[derive(Default)]
pub struct Kept {
    heard: Mutex<HashMap<(DeviceId, Part), Heard>>,
    picked: Mutex<Option<DeviceId>>,
    taken: Mutex<taken::Taken>,
    writer: kept::Writing,
}

/// What a pass of the feed hands on of the home: the layout of each worktree that changed, then
/// the home, where what it's made of changed.
pub struct Pass {
    pub layouts: Vec<Update>,
    pub home: Option<Home>,
}

/// Follows each part the home is made of on `host` from now on (`follows`), its lists asked for
/// now, each at once with the others so one that doesn't answer keeps none of the rest back, and
/// again each time the host's connection is up again; and of a Mac what its app says. Done once
/// each of its lists answered; the first that failed, else.
pub fn follow(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    let mut asked = Vec::new();
    for part in Part::of(shared.is_mac(host)) {
        let followed = Followed::Part(host, *part);
        if part.of_app() {
            follows::follow(shared, &followed)?;
        } else {
            asked.push(follows::ask(shared, &followed)?);
        }
    }
    (asked.iter())
        .map(|told| follows::answered(shared, told))
        .fold(Ok(()), Result::and)
}

/// The person picked `host` on the home, or every host: the home is listed for it from now on, in
/// its spaces while it's a Mac with spaces, else in those of the first Mac with any.
pub fn pick(shared: &Shared, host: Option<DeviceId>) {
    *shared.home.picked.lock() = host;
    shared.feed.changed();
}

/// `part` of `host` answered, or can't be followed, asked on the connection numbered `on`, in the
/// session with its app numbered `app`, 0 for a part not asked of the app; none is heard when it
/// was asked with no connection up, as one dialed then has it asked again.
pub fn heard_on(shared: &Shared, host: DeviceId, part: Part, on: Option<u64>, app: u64) {
    let Some(on) = on else {
        return;
    };
    let heard = Heard { on, app };
    if shared.home.heard.lock().insert((host, part), heard) != Some(heard) {
        shared.feed.changed();
    }
}

/// Forgets all of `host`'s, in the phone's folder too: it was removed.
pub fn forget(shared: &Shared, host: &DeviceId) {
    shared.home.heard.lock().retain(|(of, _), _| of != host);
    shared.home.taken.lock().forget(*host);
    shared.home.writer.write(kept::Saving::Write);
    shared.feed.changed();
}

/// What the feed hands on of the home now, in the pool `state` lists: the answers of each of its
/// hosts taken where they're whole on the connection up to it now, and then, once the home took
/// something of every host, the layouts and the home that changed; none while a host it took
/// nothing of yet holds it back, and out of a pool.
pub fn pass(shared: &Shared, state: &State) -> Option<Pass> {
    let State::Member { devices, .. } = state else {
        return None;
    };
    let hosts: Vec<DeviceId> = (devices.iter())
        .filter(|device| device.address.is_some() && device.state != DeviceState::ThisDevice)
        .map(|device| device.key)
        .collect();
    let macs = shared.macs();
    let heard = shared.home.heard.lock().clone();
    let picked = *shared.home.picked.lock();
    let mut taken = shared.home.taken.lock();
    taken.retain(&hosts);
    let mut settled = true;
    for host in &hosts {
        let reach = shared.connections.reach(host);
        let mac = macs.contains(host);
        let heard_of = |part| heard.get(&(*host, part)).copied();
        match settled::taking(reach, mac, heard_of, taken.has(host)) {
            settled::Taking::Take => taken.take(shared, *host),
            settled::Taking::Keep => {}
            settled::Taking::Wait => settled = false,
        }
    }
    settled.then(|| taken.made(shared, taken::Of { hosts, macs, picked }))
}

/// Has the answers the home was made of kept in the phone's folder once the home they made was
/// handed on, as they are once the changes to them gathered.
pub fn keep(shared: &Shared) {
    shared.home.writer.write(kept::Saving::Gather);
}

#[cfg(test)]
mod tests;
