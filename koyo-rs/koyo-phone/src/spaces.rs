//! A Mac's spaces as its sidebar has them (`docs/sidebar.md` 4), followed through the Mac's app
//! (`koyo.app.v1`'s projects): each space, in the order their marks show, by its id and its name,
//! with its projects in the order the sidebar lists them, each by its key with its worktrees by
//! their ids in the sidebar's order, so the phone lists the pool's projects and their worktrees as
//! that Mac does; and the space the Mac's sidebar shows. Which of the spaces the phone shows is
//! the phone's own: nothing here tells the Mac. Each Mac's spaces are kept as it listed them last,
//! while its app can't be followed too, with a revision that moves as they change, for the home to
//! take with the rest of its host's answers and be listed in (`home`).

use std::sync::Arc;

use koyo_app_api::ops::project::{ProjectList, ProjectListOutput};
use koyo_app_api::ops::shared::{NoInput, ProjectKey};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::{Key, WorktreeId};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::answered::Answered;
use crate::error::PhoneError;
use crate::follows::{Handed, Watching};
use crate::home::{self, Part};
use crate::macs;
use crate::shared::Shared;

/// Each Mac's spaces as its app listed them last.
#[derive(Default)]
pub struct Spaces {
    heard: Mutex<Answered<Sidebar>>,
}

/// A Mac's spaces, in the order their marks show, and the id of the one its sidebar shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sidebar {
    pub spaces: Vec<Space>,
    pub shown: u64,
}

/// A space of a Mac's sidebar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    /// What it's known by, whatever its place among the spaces.
    pub id: u64,
    pub name: String,
    /// Its projects the Mac's window lists, in the order its sidebar lists them.
    pub projects: Vec<Placed>,
}

/// A project as a Mac's sidebar lists it: by its key, with its worktrees by their ids in the
/// order the sidebar lists them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub key: Key,
    pub worktrees: Vec<WorktreeId>,
}

impl From<ProjectListOutput> for Sidebar {
    /// The spaces of `listed`, each project of a space that the window lists with the worktrees
    /// it lists of it; one it doesn't list, as while a project leaves, isn't.
    fn from(listed: ProjectListOutput) -> Sidebar {
        let spaces = (listed.spaces.into_iter())
            .map(|space| Space {
                id: space.id,
                name: space.name,
                projects: (space.projects.iter())
                    .filter_map(|key| listed.projects.iter().find(|project| project.key == *key))
                    .map(|project| Placed {
                        key: key(project.key.clone()),
                        worktrees: (project.worktrees.iter())
                            .map(|worktree| WorktreeId(worktree.id.clone()))
                            .collect(),
                    })
                    .collect(),
            })
            .collect();
        Sidebar {
            spaces,
            shown: listed.shown_space,
        }
    }
}

/// `key`, as the app says it, as the hosts' workspace services key a project.
fn key(key: ProjectKey) -> Key {
    match key {
        ProjectKey::Remote { remote } => Key::Remote { remote },
        ProjectKey::Minted { id } => Key::Minted { id },
    }
}

/// Follows the spaces of the Mac `host`'s app.
pub fn watch(phone: &Arc<Shared>, host: DeviceId) -> Result<Box<dyn Watching>, PhoneError> {
    macs::watch::<ProjectList>(phone, host, NoInput {}, move |listed| Handed::Spaces {
        mac: host,
        sidebar: Sidebar::from(listed),
    })
}

/// The Mac `mac`'s spaces are `sidebar` now, as asked on its connection numbered `on`, in the
/// session with its app numbered `app`: the home is made again.
pub fn took(phone: &Shared, mac: DeviceId, sidebar: Sidebar, (on, app): (Option<u64>, u64)) {
    let changed = phone.spaces.heard.lock().set(mac, sidebar);
    home::heard_on(phone, mac, Part::Spaces, on, app);
    if changed {
        phone.feed.changed();
    }
}

/// Takes the spaces the Mac `mac` listed last into `taken`, the home's, where they changed since:
/// whether they did.
pub fn take(shared: &Shared, mac: DeviceId, taken: &mut Answered<Sidebar>) -> bool {
    taken.take(&shared.spaces.heard.lock(), mac)
}

/// The spaces the home is listed in, of `sidebars`, each Mac's: those of the Mac `picked` while it
/// has any, else of the first Mac, in the order of their keys, that has any; none with none.
pub fn near(sidebars: &Answered<Sidebar>, picked: Option<DeviceId>) -> Option<&Sidebar> {
    let spaced = |mac: &DeviceId| {
        sidebars
            .get(mac)
            .filter(|sidebar| !sidebar.spaces.is_empty())
    };
    if let Some(sidebar) = picked.as_ref().and_then(spaced) {
        return Some(sidebar);
    }
    let first = sidebars
        .iter()
        .map(|(mac, _)| mac)
        .filter(|mac| spaced(mac).is_some())
        .min()?;
    spaced(first)
}

/// Forgets the spaces of `mac`: it was removed.
pub fn forget(phone: &Shared, mac: &DeviceId) {
    phone.spaces.heard.lock().remove(mac);
}

#[cfg(test)]
mod tests;
