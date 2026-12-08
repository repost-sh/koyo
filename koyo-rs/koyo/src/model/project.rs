//! A project of the window (`docs/hosts.md` 3.1): its key, its name, and what each host that
//! holds it has of it, its checkouts beside. Each worktree is listed once, on the host its
//! current copy is on (`docs/hosts.md` 3.2, `koyo_workspace_control::current`).

use gpui_kit::SharedString;
use koyo_workspace_control::current::{Rank, current};

use super::BranchUnit;
use crate::place::{HostId, Key, Listed, Seat, WorktreeId};

/// A project, by its key (`docs/hosts.md` 3.1): every host's checkouts of its repository, as
/// each host last listed them, or as the window kept them while no host holding them has been
/// heard from.
#[derive(Clone, Debug)]
pub struct Project {
    /// What it's known by on every host that holds it.
    pub key: Key,
    pub name: SharedString,
    /// Every host's checkouts of it, empty until a host listed them or the window kept them.
    pub branches: Vec<BranchUnit>,
    pub active_branch: usize,
    /// The hosts that hold it, each with its folder there: one at least, as a project no host
    /// holds is none of the window's.
    parts: Parts,
}

/// The hosts that hold a project, by host, this machine's first: one at least, as a project no
/// host holds is none of the window's.
#[derive(Clone, Debug)]
struct Parts(Vec<Part>);

impl Parts {
    /// Where `host`'s part is, or where it would go.
    fn find(&self, host: &HostId) -> Result<usize, usize> {
        self.0.binary_search_by(|part| part.seat.host.cmp(host))
    }

    /// With the host of `seat` holding it there.
    fn hold(&mut self, seat: Seat) {
        match self.find(&seat.host) {
            Ok(at) => self.0[at].seat = seat,
            Err(at) => self.0.insert(at, Part::at(seat)),
        }
    }

    /// Without `host`'s part: false, and as it was, when that's the only one.
    fn let_go(&mut self, host: &HostId) -> bool {
        let Ok(at) = self.find(host) else {
            return true;
        };
        if self.0.len() == 1 {
            return false;
        }
        self.0.remove(at);
        true
    }
}

/// A host's part of a project: where the project is on the host, as the host lists it, and how
/// its worktrees there last read.
#[derive(Clone, Debug)]
pub struct Part {
    /// Its main checkout on the host, by which the host knows the project.
    pub seat: Seat,
    /// Why its worktrees there could not be read the last time they were asked for.
    pub error: Option<SharedString>,
    /// The number of the worktree listing shown, so an older one arriving late is ignored.
    pub read: u64,
    /// The GitHub user the person's own branches are prefixed with there, once git's listing
    /// said: what the sidebar leaves off their worktrees' names.
    pub user: Option<SharedString>,
    /// What the host last listed of its worktrees, once it has.
    pub heard: Option<Heard>,
}

/// A host's worktrees of a project as it last listed them, and the number of that listing among
/// all the window took in (`Workspace::set_worktrees`), which a later one has higher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    pub taken: u64,
    pub worktrees: Vec<Listed>,
}

impl Part {
    fn at(seat: Seat) -> Self {
        Part {
            seat,
            error: None,
            read: 0,
            user: None,
            heard: None,
        }
    }
}

impl Project {
    /// The project known by `key` and called `name`, which the host of `seat` holds there, its
    /// worktrees not yet read.
    pub fn new(key: Key, name: impl Into<SharedString>, seat: Seat) -> Self {
        Project {
            key,
            name: name.into(),
            branches: Vec::new(),
            active_branch: 0,
            parts: Parts(vec![Part::at(seat)]),
        }
    }

    /// The project whose main checkout is `seat`, named by it as a host would: what a test,
    /// which reaches no host, adds.
    #[cfg(test)]
    pub fn stand_in(seat: Seat) -> Self {
        Project::new(seat.stand_in_key(), seat.stand_in_project_name(), seat)
    }

    pub fn initials(&self) -> SharedString {
        self.name
            .split(['-', '_', ' '])
            .filter_map(|word| word.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase()
            .into()
    }

    pub fn branch(&self) -> Option<&BranchUnit> {
        self.branches.get(self.active_branch)
    }

    /// The hosts that hold it, each with its folder there, this machine's first.
    pub fn parts(&self) -> impl Iterator<Item = &Part> {
        self.parts.0.iter()
    }

    /// Its part on `host`, if the host holds it.
    pub fn part(&self, host: &HostId) -> Option<&Part> {
        self.parts.find(host).ok().map(|at| &self.parts.0[at])
    }

    /// Its part on `host`, to change, if the host holds it.
    pub fn part_mut(&mut self, host: &HostId) -> Option<&mut Part> {
        let at = self.parts.find(host).ok()?;
        Some(&mut self.parts.0[at])
    }

    /// Its part on the host that acts for it where a host must be picked, until the person picks
    /// one (`docs/hosts.md` 6.4): this machine's when it holds it, else the first host's. Its
    /// folder there is the one app control names it by.
    pub fn first_part(&self) -> &Part {
        &self.parts.0[0]
    }

    /// The seat of its main checkout on this machine, if this machine holds it.
    pub fn here(&self) -> Option<&Seat> {
        self.part(&HostId::This).map(|part| &part.seat)
    }

    /// Notes that the host of `seat` holds it there.
    pub(crate) fn hold(&mut self, seat: Seat) {
        self.parts.hold(seat);
    }

    /// Lets go of what `host` held of it: its part and its checkouts there, a worktree another
    /// host lists too listed there, all in `order` (`settle`), the selected one moving to the
    /// main checkout left. False, and as it was, when no other host holds it.
    pub(super) fn let_go(&mut self, host: &HostId, order: &[WorktreeId]) -> bool {
        if !self.parts.let_go(host) {
            return false;
        }
        self.branches.retain(|unit| unit.host != *host);
        self.settle(order);
        true
    }

    /// Lists each worktree the hosts heard from list once, on the host its current copy is on,
    /// with its tabs wherever it was: of the copies, the one that moved most, and of those, the
    /// one listed last (`docs/hosts.md` 3.2). Those of a host not heard from yet stay as the
    /// window kept them, unless a host heard from lists them, and so does one under way to
    /// another host that its host no longer lists: its host parks it as the move ends, which the
    /// window may hear before the host it went to lists it (4.3). A host's come after the hosts
    /// before it, in its order, and every host's in `order` by their ids, those it doesn't name
    /// after them (`docs/sidebar.md` 5). The selected one stays selected; if it went, a main
    /// checkout is.
    pub(super) fn settle(&mut self, order: &[WorktreeId]) {
        let selected = self.branch().map(|unit| unit.id.clone());
        let parts = &self.parts.0;
        let copies = parts.iter().flat_map(|part| {
            let heard = part.heard.iter();
            heard.flat_map(move |heard| {
                heard.worktrees.iter().map(move |listed| {
                    let rank = Rank {
                        moves: listed.moves,
                        listing: heard.taken,
                    };
                    (&listed.id, rank, part.seat.host)
                })
            })
        });
        let current = current(copies);
        let heard = |host: &HostId| {
            (parts.iter()).any(|part| part.seat.host == *host && part.heard.is_some())
        };
        let mut previous = std::mem::take(&mut self.branches);
        let mut branches: Vec<BranchUnit> = Vec::new();
        for part in parts {
            let host = part.seat.host;
            let listed = part.heard.iter().flat_map(|heard| &heard.worktrees);
            for listed in listed.filter(|listed| current.get(&listed.id) == Some(&host)) {
                let unit = match previous.iter().position(|unit| unit.id == listed.id) {
                    Some(at) => previous.remove(at).reported(host, listed),
                    None => BranchUnit::listed(host, listed),
                };
                branches.push(unit);
            }
        }
        let kept = (previous.into_iter()).filter(|unit| !heard(&unit.host) || unit.is_under_way());
        let mut branches: Vec<BranchUnit> = kept.chain(branches).collect();
        branches.sort_by_key(|unit| unit.host);
        if !order.is_empty() {
            branches.sort_by_cached_key(|unit| {
                let kept = order.iter().position(|id| *id == unit.id);
                kept.unwrap_or(order.len())
            });
        }
        self.branches = branches;
        self.reselect(selected);
    }

    /// The GitHub user the person's own branches are prefixed with on `host`, once it said.
    pub fn user(&self, host: &HostId) -> Option<&str> {
        self.part(host)?.user.as_deref()
    }

    /// Why its worktrees couldn't be read on a host, the first host's that said.
    pub fn error(&self) -> Option<&SharedString> {
        self.parts().find_map(|part| part.error.as_ref())
    }
}

#[cfg(test)]
mod tests;
