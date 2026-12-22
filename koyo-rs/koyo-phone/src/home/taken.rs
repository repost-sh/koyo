//! What the home took of each host (`settled`): its projects and their worktrees, in the pool's
//! one list with every other host's (`projects::list`), its chats, its terminals, and of a Mac
//! its tabs, also as the home draws them, and its spaces; each as the host answered it last when
//! it was taken, none of a part it never answered. A part is taken again only once its revision
//! moved (`answered`), and of a Mac's tabs only the worktrees whose tabs changed. What changed
//! since the home was made last says what's made again: the layouts of every worktree as a
//! project changed, else of those whose tabs did; the home, as anything it draws did.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use koyo_pool_api::{Build, DeviceId};
use koyo_workspace_api::WorktreeId;

use super::kept::{Cache, Cached};
use super::{Home, Pass, TabShape, rows, tree};
use crate::answered::Answered;
use crate::layouts::{self, LaidTab, Layout, Listed};
use crate::lists;
use crate::projects::list::OneList;
use crate::shared::Shared;
use crate::spaces::{self, Sidebar};
use crate::update::{ListedTerminal, ListedThread};

/// Each Mac's tabs as the home draws them, each worktree's by its id.
pub type Shapes = HashMap<WorktreeId, Vec<TabShape>>;

/// What the home took of each host.
#[derive(Default)]
pub struct Taken {
    /// The hosts it took, at least once.
    hosts: HashSet<DeviceId>,
    projects: OneList,
    threads: Answered<Vec<Arc<ListedThread>>>,
    terminals: Answered<Vec<Arc<ListedTerminal>>>,
    tabs: Answered<Listed>,
    shapes: HashMap<DeviceId, Shapes>,
    sidebars: Answered<Sidebar>,
    changed: Changed,
    /// What else the home was made of last; none before it was made.
    made_of: Option<Of>,
}

/// What changed since the home was made last.
#[derive(Default)]
struct Changed {
    /// A host's projects, which the pool's list and every worktree's layout are made of again.
    projects: bool,
    /// The worktrees whose tabs changed, of each Mac.
    tabs: HashMap<DeviceId, HashSet<WorktreeId>>,
    /// Anything the home draws.
    home: bool,
}

impl Changed {
    /// Everything changed: what else the home is made of, or a host left.
    fn all() -> Changed {
        Changed {
            projects: true,
            tabs: HashMap::new(),
            home: true,
        }
    }
}

/// What else the home is made of: the pool's hosts, its Macs, and the host picked on the home.
#[derive(Clone, PartialEq)]
pub struct Of {
    pub hosts: Vec<DeviceId>,
    pub macs: HashSet<DeviceId>,
    pub picked: Option<DeviceId>,
}

impl Taken {
    /// Whether it took `host`, at least once.
    pub fn has(&self, host: &DeviceId) -> bool {
        self.hosts.contains(host)
    }

    /// Takes what `host` answered last of each part where it changed since, in place of what it
    /// took of it before; what it took of a part the host hasn't answered since the phone started
    /// stays.
    pub fn take(&mut self, shared: &Shared, host: DeviceId) {
        let new = self.hosts.insert(host);
        let projects = lists::take_projects(shared, host, &mut self.projects);
        let threads = lists::take_threads(shared, host, &mut self.threads);
        let terminals = lists::terminals::take(shared, host, &mut self.terminals);
        let sidebar = spaces::take(shared, host, &mut self.sidebars);
        let tabs = layouts::take(shared, host, &mut self.tabs);
        let shapes = self.shape(host, &tabs);
        if !tabs.is_empty() {
            self.changed.tabs.entry(host).or_default().extend(tabs);
        }
        self.changed.projects |= projects;
        self.changed.home |= new || projects || threads || terminals || sidebar || shapes;
    }

    /// Draws the tabs taken of the worktrees `changed` of the Mac `mac` as the home does; whether
    /// that changed what it draws.
    fn shape(&mut self, mac: DeviceId, changed: &HashSet<WorktreeId>) -> bool {
        let listed = self.tabs.get(&mac);
        let shaped = self.shapes.entry(mac).or_default();
        let mut drawn = false;
        for id in changed {
            let now: Option<Vec<TabShape>> =
                (listed.and_then(|listed| listed.get(id))).map(|tabs| tabs.iter().map(rows::shape).collect());
            if shaped.get(id) == now.as_ref() {
                continue;
            }
            drawn = true;
            match now {
                Some(now) => drop(shaped.insert(id.clone(), now)),
                None => drop(shaped.remove(id)),
            }
        }
        drawn
    }

    /// Forgets `host`: it left the pool.
    pub fn forget(&mut self, host: DeviceId) {
        if !self.hosts.remove(&host) {
            return;
        }
        self.projects.forget(host);
        self.threads.remove(&host);
        self.terminals.remove(&host);
        self.tabs.remove(&host);
        self.shapes.remove(&host);
        self.sidebars.remove(&host);
        self.changed = Changed::all();
    }

    /// Forgets every host taken that isn't among `hosts`, the pool's.
    pub fn retain(&mut self, hosts: &[DeviceId]) {
        let gone: Vec<DeviceId> = (self.hosts.iter())
            .filter(|host| !hosts.contains(host))
            .copied()
            .collect();
        for host in gone {
            self.forget(host);
        }
    }

    /// What the home hands on now that it took every host of `of`: the layouts that changed, and
    /// the home, where what it's made of changed since it was made last.
    pub fn made(&mut self, shared: &Shared, of: Of) -> Pass {
        if self.made_of.as_ref() != Some(&of) {
            self.changed = Changed::all();
        }
        let every = self.changed.projects;
        if every {
            self.projects.list();
        }
        let layouts = if every || !self.changed.tabs.is_empty() {
            let only = (!every).then_some(&self.changed.tabs);
            layouts::hand_on(shared, self.layouts(&of, only), every)
        } else {
            Vec::new()
        };
        let home = self.changed.home.then(|| self.home(&of));
        self.changed = Changed::default();
        self.made_of = Some(of);
        Pass { layouts, home }
    }

    /// The layout of each worktree of the pool's list on a host of `of`, or of those `only` the
    /// worktrees whose tabs changed of the Mac that lays it out, by its host and its id, as the app
    /// of that Mac listed its tabs; none where none does.
    fn layouts(
        &self,
        of: &Of,
        only: Option<&HashMap<DeviceId, HashSet<WorktreeId>>>,
    ) -> Vec<((DeviceId, WorktreeId), Option<Layout>)> {
        let holders = self.projects.holders();
        let changed = |mac: Option<DeviceId>, id: &WorktreeId| {
            only.is_none_or(|only| mac.and_then(|mac| only.get(&mac)).is_some_and(|ids| ids.contains(id)))
        };
        (self.projects.shown().iter())
            .flat_map(|project| {
                let holding = holders.get(&project.key).map_or(&[][..], Vec::as_slice);
                (project.worktrees.iter())
                    .filter(|worktree| of.hosts.contains(&worktree.host))
                    .filter(move |worktree| {
                        let mac = layouts::mac_among(worktree.host, holding, &of.macs);
                        changed(mac, &worktree.checkout.id)
                    })
                    .map(move |worktree| {
                        let id = &worktree.checkout.id;
                        let tabs = |mac: &DeviceId| self.tabs.get(mac);
                        let laid = layouts::arranged(tabs, (worktree.host, holding), &of.macs, id);
                        let layout = laid.map(|(mac, tabs): (DeviceId, &[LaidTab])| Layout {
                            mac,
                            tabs: tabs.to_vec(),
                        });
                        ((worktree.host, id.clone()), layout)
                    })
            })
            .collect()
    }

    /// The home of what it took, and of `of`.
    fn home(&self, of: &Of) -> Home {
        tree::home(&tree::Parts {
            hosts: &of.hosts,
            projects: self.projects.shown(),
            holders: self.projects.holders(),
            macs: &of.macs,
            shapes: &self.shapes,
            picked: of.picked,
            sidebar: spaces::near(&self.sidebars, of.picked),
            threads: &self.threads,
            terminals: &self.terminals,
        })
    }

    /// The number of the newest listing of projects it took.
    pub fn newest(&self) -> u64 {
        self.projects.newest()
    }

    /// What it took, as the phone's folder keeps it, of the phone's build `build`.
    pub fn cache(&self, build: &Build) -> Cache {
        let hosts = (self.hosts.iter())
            .map(|host| Cached {
                key: *host,
                projects: self.projects.listed(host).cloned(),
                threads: self.threads.get(host).cloned(),
                terminals: self.terminals.get(host).cloned(),
                tabs: self.tabs.get(host).cloned(),
                sidebar: self.sidebars.get(host).cloned(),
            })
            .collect();
        Cache::new(build.clone(), hosts, self.projects.shown().to_vec())
    }

    /// What `cache`, as the phone's folder kept it, says the home took of each host: each part
    /// at a revision no answer of this run has.
    pub fn of_cache(cache: Cache) -> Taken {
        let (hosts, shown) = cache.into_parts();
        let mut taken = Taken::default();
        let mut listed = Vec::new();
        for cached in hosts {
            let host = cached.key;
            taken.hosts.insert(host);
            if let Some(projects) = cached.projects {
                listed.push((host, projects));
            }
            if let Some(threads) = cached.threads {
                taken.threads.put(host, threads, 0);
            }
            if let Some(terminals) = cached.terminals {
                taken.terminals.put(host, terminals, 0);
            }
            if let Some(tabs) = cached.tabs {
                let ids: HashSet<WorktreeId> = tabs.keys().cloned().collect();
                taken.tabs.put(host, tabs, 0);
                taken.shape(host, &ids);
            }
            if let Some(sidebar) = cached.sidebar {
                taken.sidebars.put(host, sidebar, 0);
            }
        }
        taken.projects = OneList::of_kept(listed, shown);
        taken
    }
}

#[cfg(test)]
mod tests;
