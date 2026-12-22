//! The pool's projects as one list, of what the home took of each host's listing (`Held` keeps
//! them as each host says them): each project once, by its key, in the order the hosts list them,
//! the hosts in the order of their keys; each worktree once, where the pool's one list puts it,
//! a worktree under way kept where the list last showed it. A project a host no longer lists takes
//! its worktrees there out of the list, and a host forgotten takes all of its.

use std::collections::{BTreeMap, HashMap};

use koyo_pool_api::DeviceId;
use koyo_workspace_api::current::{Listing, Placed, Shown, one_list};
use koyo_workspace_api::{self as workspace, Key};

use super::{Listed, Project, Worktree};

/// What the home took of each host's listing, the list as it was last given, and the hosts that
/// hold each of its projects.
#[derive(Default)]
pub struct OneList {
    hosts: BTreeMap<DeviceId, Listed>,
    shown: Vec<Project>,
    holders: HashMap<Key, Vec<DeviceId>>,
}

impl OneList {
    /// Takes in `listed` as what `host` lists, in place of what it listed before, unless it's
    /// what was taken; a project it no longer lists takes its worktrees there out of the list.
    /// Whether that changed what's held.
    pub fn take(&mut self, host: DeviceId, listed: &Listed) -> bool {
        let was = self.hosts.get(&host);
        if was.is_some_and(|was| was.revision() == listed.revision()) {
            return false;
        }
        self.drop_gone(host, &listed.projects);
        self.hosts.insert(host, listed.clone());
        true
    }

    /// Forgets what `host` listed: it left the pool, and its worktrees leave the list.
    pub fn forget(&mut self, host: DeviceId) {
        self.drop_gone(host, &[]);
        self.hosts.remove(&host);
    }

    /// The pool's projects as one list, as last given (`list`).
    pub fn shown(&self) -> &[Project] {
        &self.shown
    }

    /// The hosts that hold each project of the list as last given among their projects, by its
    /// key, in the order of their keys.
    pub fn holders(&self) -> &HashMap<Key, Vec<DeviceId>> {
        &self.holders
    }

    /// The number of the newest listing taken in.
    pub fn newest(&self) -> u64 {
        self.hosts.values().map(Listed::revision).max().unwrap_or_default()
    }

    /// What's held of `host`, once it took anything of it.
    pub fn listed(&self, host: &DeviceId) -> Option<&Listed> {
        self.hosts.get(host)
    }

    /// What's held of `hosts` (`listed`), each by its key, and the list as it was last given,
    /// `shown`, as they were kept.
    pub fn of_kept(hosts: Vec<(DeviceId, Listed)>, shown: Vec<Project>) -> OneList {
        OneList {
            hosts: hosts.into_iter().collect(),
            shown,
            holders: HashMap::new(),
        }
    }

    /// Takes the worktrees on `host` of each project it listed and doesn't list among `projects`
    /// out of the list as last given: what a host lists of a project it no longer holds stays
    /// nowhere.
    fn drop_gone(&mut self, host: DeviceId, projects: &[workspace::Project]) {
        let Some(listed) = self.hosts.get(&host) else {
            return;
        };
        let gone: Vec<&Key> = (listed.projects.iter())
            .filter(|was| !projects.iter().any(|project| project.key == was.key))
            .map(|was| &was.key)
            .collect();
        for project in &mut self.shown {
            if gone.contains(&&project.key) {
                project.worktrees.retain(|worktree| worktree.host != host);
            }
        }
    }

    /// Gives the pool's projects as one list, and the hosts that hold each, as it holds them now:
    /// kept as the list last given.
    pub fn list(&mut self) -> &[Project] {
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
        self.holders = (list.iter())
            .map(|project| (project.key.clone(), self.holding(&project.key)))
            .collect();
        self.shown = list;
        &self.shown
    }

    /// The hosts that hold the project known by `key` among their projects, in the order of their
    /// keys.
    fn holding(&self, key: &Key) -> Vec<DeviceId> {
        (self.hosts.iter())
            .filter(|(_, listed)| listed.projects.iter().any(|project| project.key == *key))
            .map(|(host, _)| *host)
            .collect()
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
