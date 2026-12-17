//! The pool's projects as one list, as the window has them (`docs/hosts.md` 3.1, 3.2, 6.6): what
//! each followed host last listed, its projects and the worktrees of each, kept while it can't be
//! reached and gone once it's removed, grouped into one list, each project once by its key and
//! each worktree once by its id where the pool's one list puts it, as the window's does
//! (`koyo_workspace_api::current`): a worktree under way stays where the list last showed it
//! until a host lists it. The window's list holds its tabs and the person's order too; the
//! phone's holds the projects alone.
//!
//! What a host lists comes as a call's answer or unasked, as it changes, and the two can cross:
//! every listing taken in is numbered, and an answer is taken in only where nothing about the
//! same thing was taken in since its call was made, as the window numbers the listings it reads.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use koyo_pool_api::DeviceId;
use koyo_workspace_api::current::{Listing, Placed, Shown, one_list};
use koyo_workspace_api::{self as workspace, Key, words};
use serde::{Deserialize, Serialize};

/// A project of the pool, by its key: what every host that holds it lists of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// What it's known by on every host that holds it.
    pub key: Key,
    /// What the first host that holds it calls it, the hosts in the order of their keys.
    pub name: String,
    /// Its worktrees, each once, on the host it's current on: the hosts in the order of their
    /// keys, and each host's in the order it lists them, its main checkout first.
    pub worktrees: Vec<Worktree>,
}

/// A worktree of the pool's, and the host it's current on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    pub host: DeviceId,
    #[serde(flatten)]
    pub checkout: workspace::Worktree,
    /// What the Mac's row says of its container in Cloud: the step of its making under way,
    /// "Making the container", or in the worktree an agent sets the project's environment up in,
    /// "Making monorepo's container"; the step that failed, "Couldn't install dependencies".
    /// None for a folder, and once its container runs: then it's ready.
    pub said: Option<String>,
}

impl Worktree {
    /// `checkout`, a worktree of the project called `project`, current on `host`.
    pub fn of(host: DeviceId, checkout: workspace::Worktree, project: &str) -> Worktree {
        let said = (checkout.container.as_ref()).and_then(|container| {
            words::container::row(container, checkout.head.branch(), project)
        });
        Worktree {
            host,
            checkout,
            said,
        }
    }
}

/// What each followed host last listed, how many listings were taken in, and the list as it was
/// last given.
#[derive(Default)]
pub struct Held {
    hosts: BTreeMap<DeviceId, Listed>,
    /// The number of the last listing taken in.
    taken: u64,
    shown: Vec<Project>,
}

/// A host's projects, the number of the listing they came in, and the worktrees of each, by
/// its folder there.
struct Listed {
    projects: Vec<workspace::Project>,
    taken: u64,
    worktrees: HashMap<PathBuf, Worktrees>,
}

/// A project's worktrees on a host, and the number of the listing they came in.
struct Worktrees {
    listed: Vec<workspace::Worktree>,
    taken: u64,
}

impl Held {
    /// The number a call made now is answered under: what's taken in after it is newer than the
    /// answer.
    pub fn asked(&self) -> u64 {
        self.taken
    }

    /// Whether `host`'s projects are followed.
    pub fn follows(&self, host: &DeviceId) -> bool {
        self.hosts.contains_key(host)
    }

    /// Follows `host`'s projects from now on, if they weren't: what it says of them is taken in.
    /// The number the calls that follow them now are answered under.
    pub fn follow(&mut self, host: DeviceId) -> u64 {
        self.hosts.entry(host).or_insert_with(|| Listed {
            projects: Vec::new(),
            taken: 0,
            worktrees: HashMap::new(),
        });
        self.taken
    }

    /// `host`'s projects are `projects`, as a call made at `asked` answered: taken in unless it
    /// isn't followed or what it said of them was taken in since. The worktrees of a project it
    /// no longer lists go.
    pub fn answered(&mut self, host: DeviceId, projects: Vec<workspace::Project>, asked: u64) {
        let Some(listed) = self.hosts.get_mut(&host) else {
            return;
        };
        if listed.taken > asked {
            return;
        }
        self.taken += 1;
        listed.taken = self.taken;
        listed
            .worktrees
            .retain(|path, _| projects.iter().any(|project| project.path == *path));
        let gone: Vec<Key> = (listed.projects.iter())
            .filter(|was| !projects.iter().any(|project| project.key == was.key))
            .map(|was| was.key.clone())
            .collect();
        listed.projects = projects;
        for project in &mut self.shown {
            if gone.contains(&project.key) {
                project.worktrees.retain(|worktree| worktree.host != host);
            }
        }
    }

    /// `host` said its projects are `projects` now: taken in if it's followed, with the folders
    /// of the new ones, whose worktrees nothing lists yet.
    pub fn told(
        &mut self,
        host: DeviceId,
        projects: Vec<workspace::Project>,
    ) -> Option<Vec<PathBuf>> {
        self.answered(host, projects, self.taken);
        let listed = self.hosts.get(&host)?;
        let new = (listed.projects.iter())
            .filter(|project| !listed.worktrees.contains_key(&project.path))
            .map(|project| project.path.clone())
            .collect();
        Some(new)
    }

    /// `host`'s `project` has `worktrees`, as a call made at `asked` answered: taken in unless
    /// `host` doesn't list the project or what it said of them was taken in since. Whether they
    /// were taken in.
    pub fn listed(
        &mut self,
        host: DeviceId,
        project: PathBuf,
        worktrees: Vec<workspace::Worktree>,
        asked: u64,
    ) -> bool {
        let Some(listed) = self.hosts.get_mut(&host) else {
            return false;
        };
        let listing = listed.projects.iter().any(|listed| listed.path == project);
        let newer = (listed.worktrees.get(&project)).is_some_and(|held| held.taken > asked);
        if !listing || newer {
            return false;
        }
        self.taken += 1;
        let taken = self.taken;
        listed.worktrees.insert(
            project,
            Worktrees {
                listed: worktrees,
                taken,
            },
        );
        true
    }

    /// `host` said `project`'s worktrees are `worktrees` now: taken in if it lists the project.
    pub fn told_worktrees(
        &mut self,
        host: DeviceId,
        project: PathBuf,
        worktrees: Vec<workspace::Worktree>,
    ) -> bool {
        self.listed(host, project, worktrees, self.taken)
    }

    /// The worktree `id` of `project` as `host` last listed it, if it did.
    pub fn worktree(
        &self,
        host: DeviceId,
        project: &Path,
        id: &workspace::WorktreeId,
    ) -> Option<&workspace::Worktree> {
        let listed = self.hosts.get(&host)?.worktrees.get(project)?;
        listed.listed.iter().find(|worktree| worktree.id == *id)
    }

    /// The hosts that hold the project of the worktree `id` among their projects, its main
    /// checkout there, in the order of their keys: none when the list as last given has no such
    /// worktree.
    pub fn holders(&self, id: &workspace::WorktreeId) -> Vec<DeviceId> {
        let project = (self.shown.iter())
            .find(|project| project.worktrees.iter().any(|worktree| worktree.checkout.id == *id));
        let Some(key) = project.map(|project| &project.key) else {
            return Vec::new();
        };
        (self.hosts.iter())
            .filter(|(_, listed)| listed.projects.iter().any(|project| project.key == *key))
            .map(|(host, _)| *host)
            .collect()
    }

    /// The id of the worktree at `path` on `host`, as last listed.
    pub fn worktree_id(&self, host: DeviceId, path: &Path) -> Option<workspace::WorktreeId> {
        let listed = self.hosts.get(&host)?;
        listed
            .worktrees
            .values()
            .flat_map(|worktrees| &worktrees.listed)
            .find(|worktree| worktree.path == path)
            .map(|worktree| worktree.id.clone())
    }

    /// The main checkout of the project of the worktree `id` on `host`, as last listed.
    pub fn project_of(&self, host: DeviceId, id: &workspace::WorktreeId) -> Option<PathBuf> {
        (self.hosts.get(&host)?.worktrees.iter())
            .find(|(_, worktrees)| worktrees.listed.iter().any(|worktree| worktree.id == *id))
            .map(|(project, _)| project.clone())
    }

    /// Forgets what `host` listed: it was removed, and its worktrees leave the list. Whether its
    /// projects were followed.
    pub fn forget(&mut self, host: &DeviceId) -> bool {
        for project in &mut self.shown {
            project.worktrees.retain(|worktree| worktree.host != *host);
        }
        self.hosts.remove(host).is_some()
    }

    /// The pool's projects as one list: each once, by its key, in the order the hosts list them,
    /// the hosts in the order of their keys; each worktree once, where the pool's one list puts
    /// it. Kept as the list last given.
    pub fn list(&mut self) -> Vec<Project> {
        let mut list: Vec<Project> = Vec::new();
        for project in self.hosts.values().flat_map(|listed| &listed.projects) {
            if !list.iter().any(|shown| shown.key == project.key) {
                list.push(Project {
                    key: project.key.clone(),
                    name: project.name.clone(),
                    worktrees: Vec::new(),
                });
            }
        }
        for project in &mut list {
            project.worktrees = self.worktrees(&project.key, &project.name);
        }
        self.shown.clone_from(&list);
        list
    }

    /// The worktrees of the project known by `key`, called `name`, as the pool's one list has
    /// them, from what each host listed of it and what the list last showed.
    fn worktrees(&self, key: &Key, name: &str) -> Vec<Worktree> {
        let listings: Vec<Listing<'_, DeviceId, workspace::Worktree>> = (self.hosts.iter())
            .flat_map(|(host, listed)| {
                (listed.projects.iter())
                    .filter(|project| project.key == *key)
                    .filter_map(|project| listed.worktrees.get(&project.path))
                    .map(|worktrees| Listing {
                        at: *host,
                        taken: worktrees.taken,
                        worktrees: &worktrees.listed,
                    })
            })
            .collect();
        let was = self.shown.iter().find(|shown| shown.key == *key);
        let shown = (was.into_iter()).flat_map(|was| {
            was.worktrees.iter().map(|worktree| Shown {
                id: &worktree.checkout.id,
                at: worktree.host,
                moving: worktree.checkout.moving.as_ref(),
            })
        });
        (one_list(&listings, shown).into_iter())
            .filter_map(|placed| match placed {
                Placed::Listed { at, worktree } => Some(Worktree::of(at, worktree.clone(), name)),
                Placed::Kept { id, .. } => (was.into_iter())
                    .flat_map(|was| &was.worktrees)
                    .find(|worktree| worktree.checkout.id == *id)
                    .cloned(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
