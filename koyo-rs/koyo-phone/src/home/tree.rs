//! The home made of what it's made of (`Parts`): the pool's projects, each once by its key, as
//! the pool's one list has them, in the spaces of the Mac's sidebar the home is listed in, each
//! space's in its order and those no space holds last in the space the Mac shows, as the Mac takes
//! in a project none holds; with no Mac's spaces, all of them in the one space. Each project's
//! worktrees on the pool's hosts, in the order the sidebar lists them, those it doesn't after, in
//! the pool's order; each arranged as the app of the Mac where its project lives lays it out
//! (`layouts::arranged`), or alone where none does, or that Mac's app never answered, with its
//! rows (`rows`). A project with no worktree on a host of the pool isn't listed. Each host of the
//! pool with its sessions in none of its worktrees the home lists. The host the person picked,
//! which the app narrows the home to.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use koyo_pool_api::DeviceId;
use koyo_workspace_api::{Key, WorktreeId};

use super::rows::{self, Placed, in_order};
use super::taken::Shapes;
use super::{Home, HomeHost, HomeProject, HomeSpace, HomeWorktree};
use crate::answered::Answered;
use crate::layouts;
use crate::projects::{Project, Worktree};
use crate::spaces::Sidebar;
use crate::update::{ListedTerminal, ListedThread};

/// What the home is made of, as the home took it.
pub struct Parts<'a> {
    /// The pool's hosts, by their keys, as its state lists them.
    pub hosts: &'a [DeviceId],
    /// The pool's projects as one list.
    pub projects: &'a [Project],
    /// The hosts that hold each project among their projects, by its key, in the order of their
    /// keys.
    pub holders: &'a HashMap<Key, Vec<DeviceId>>,
    /// The pool's Macs.
    pub macs: &'a HashSet<DeviceId>,
    /// What each Mac's app listed of its worktrees' tabs, as the home draws them, once it
    /// answered.
    pub shapes: &'a HashMap<DeviceId, Shapes>,
    /// The host the person picked, or every host.
    pub picked: Option<DeviceId>,
    /// The spaces the home is listed in; none with no Mac's known.
    pub sidebar: Option<&'a Sidebar>,
    /// Each host's chats.
    pub threads: &'a Answered<Vec<Arc<ListedThread>>>,
    /// Each host's terminals.
    pub terminals: &'a Answered<Vec<Arc<ListedTerminal>>>,
}

/// The home `parts` make.
pub fn home(parts: &Parts<'_>) -> Home {
    let on_hosts = (parts.projects.iter().flat_map(|project| &project.worktrees))
        .filter(|worktree| parts.hosts.contains(&worktree.host));
    let mut placed = Placed::of(parts.hosts, on_hosts, parts.threads, parts.terminals);
    let projects: Vec<HomeProject> = (parts.projects.iter())
        .filter_map(|project| listed(parts, project, &mut placed))
        .collect();
    let hosts = (parts.hosts.iter())
        .map(|host| HomeHost {
            key: *host,
            chats_heard: parts.threads.contains(host),
            terminals_heard: parts.terminals.contains(host),
            loose: placed.loose(host),
        })
        .collect();
    Home {
        picked: parts.picked,
        spaces: spaces(projects, parts.sidebar),
        hosts,
    }
}

/// `projects` in the spaces of `sidebar`, each space's in its order and those no space holds last
/// in the space the Mac shows; with no spaces, all in the one space. Each goes in its space as it
/// is, and as a copy in another space that lists it too.
fn spaces(projects: Vec<HomeProject>, sidebar: Option<&Sidebar>) -> Vec<HomeSpace> {
    let Some(sidebar) = sidebar.filter(|sidebar| !sidebar.spaces.is_empty()) else {
        return vec![HomeSpace {
            id: None,
            name: None,
            shown: true,
            projects,
        }];
    };
    let at: HashMap<Key, usize> = (projects.iter().enumerate())
        .map(|(at, project)| (project.key.clone(), at))
        .collect();
    let mut wanted: HashMap<usize, usize> = HashMap::new();
    for placed in sidebar.spaces.iter().flat_map(|space| &space.projects) {
        if let Some(at) = at.get(&placed.key) {
            *wanted.entry(*at).or_default() += 1;
        }
    }
    let mut left: Vec<Option<HomeProject>> = projects.into_iter().map(Some).collect();
    let homeless: Vec<HomeProject> = (left.iter_mut().enumerate())
        .filter(|(at, _)| !wanted.contains_key(at))
        .filter_map(|(_, project)| project.take())
        .collect();
    let shown = (sidebar.spaces.iter())
        .find(|space| space.id == sidebar.shown)
        .map_or(sidebar.spaces[0].id, |space| space.id);
    let mut homeless = Some(homeless);
    (sidebar.spaces.iter())
        .map(|space| {
            let mut listed: Vec<HomeProject> = (space.projects.iter())
                .filter_map(|placed| at.get(&placed.key).copied())
                .filter_map(|at| {
                    let still = wanted.get_mut(&at)?;
                    *still -= 1;
                    if *still > 0 { left[at].clone() } else { left[at].take() }
                })
                .collect();
            let is_shown = space.id == shown;
            if is_shown {
                listed.extend(homeless.take().into_iter().flatten());
            }
            HomeSpace {
                id: Some(space.id),
                name: Some(space.name.clone()),
                shown: is_shown,
                projects: listed,
            }
        })
        .collect()
}

/// `project` as the home lists it, its worktrees on the pool's hosts in the sidebar's order, each
/// with its rows, its sessions taken of `placed`; none when it has none on a host of the pool.
fn listed<'a>(
    parts: &Parts<'a>,
    project: &'a Project,
    placed: &mut Placed<'a>,
) -> Option<HomeProject> {
    let order = (parts.sidebar.into_iter())
        .flat_map(|sidebar| sidebar.spaces.iter().flat_map(|space| &space.projects))
        .find(|listed| listed.key == project.key)
        .map(|listed| listed.worktrees.as_slice());
    let worktrees = match order {
        Some(order) => ordered(&project.worktrees, order),
        None => project.worktrees.iter().collect(),
    };
    let holders = parts.holders.get(&project.key).map_or(&[][..], Vec::as_slice);
    let worktrees: Vec<HomeWorktree> = (worktrees.into_iter())
        .filter(|worktree| parts.hosts.contains(&worktree.host))
        .map(|worktree| {
            let (sessions, untold) = placed.take(worktree);
            let id = &worktree.checkout.id;
            let shapes = |mac: &DeviceId| parts.shapes.get(mac);
            let laid = layouts::arranged(shapes, (worktree.host, holders), parts.macs, id);
            HomeWorktree {
                worktree: worktree.clone(),
                rows: rows::rows(sessions, laid),
                untold,
            }
        })
        .collect();
    (!worktrees.is_empty()).then(|| HomeProject {
        key: project.key.clone(),
        name: project.name.clone(),
        worktrees,
    })
}

/// `worktrees` with those `order` names first, in its order, and the rest after, as they were.
fn ordered<'a>(worktrees: &'a [Worktree], order: &[WorktreeId]) -> Vec<&'a Worktree> {
    in_order(worktrees, |worktree| order.iter().position(|id| *id == worktree.checkout.id))
}
