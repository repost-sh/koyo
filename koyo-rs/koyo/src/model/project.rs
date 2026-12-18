//! A project of the window (`docs/hosts.md` 3.1): its key, its name, and what each host that
//! holds it has of it, its checkouts beside. Each worktree is listed once, on the host its
//! current copy is on (`docs/hosts.md` 3.2, `koyo_workspace_control::current`).

use gpui_kit::SharedString;
use koyo_workspace_control::current::{Listing, Placed, Shown, one_list};

use super::BranchUnit;
use super::windows::{PerWindow, Win};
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
    /// The worktree each window selected, by its place.
    pub(super) active_branch: PerWindow<usize>,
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
            active_branch: PerWindow::new(0),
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

    /// The place of the worktree `by` selected.
    pub fn active_branch(&self, by: Win) -> usize {
        self.active_branch.get(by)
    }

    /// The worktree `by` selected.
    pub fn branch(&self, by: Win) -> Option<&BranchUnit> {
        self.branches.get(self.active_branch.get(by))
    }

    /// `by` selects the worktree at `branch`, as a window kept or brought back selects it; with
    /// none there, the one selected stays.
    pub(crate) fn select_branch(&mut self, by: Win, branch: usize) {
        if branch < self.branches.len() {
            self.active_branch.set(by, branch);
        }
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
    /// main checkout left in each window that selected it. False, and as it was, when no other
    /// host holds it.
    pub(super) fn let_go(&mut self, host: &HostId, order: &[WorktreeId]) -> bool {
        if !self.parts.let_go(host) {
            return false;
        }
        self.branches.retain(|unit| unit.host != *host);
        self.settle(order);
        true
    }

    /// Lists each worktree the hosts heard from list once, where the pool's one list puts it
    /// (`koyo_workspace_control::current`), with its tabs wherever it was, in `order` by their
    /// ids, those it doesn't name after them (`docs/sidebar.md` 5). The one each window selected
    /// stays selected; if it went, a main checkout is.
    pub(super) fn settle(&mut self, order: &[WorktreeId]) {
        let selected = self.selected_ids();
        let listings: Vec<Listing<'_, HostId, Listed>> = (self.parts.0.iter())
            .filter_map(|part| {
                let heard = part.heard.as_ref()?;
                Some(Listing {
                    at: part.seat.host,
                    taken: heard.taken,
                    worktrees: &heard.worktrees,
                })
            })
            .collect();
        let shown = self.branches.iter().map(|unit| Shown {
            id: &unit.id,
            at: unit.host,
            moving: unit.moving.as_ref(),
        });
        let placed: Vec<(WorktreeId, HostId, Option<Listed>)> = (one_list(&listings, shown))
            .into_iter()
            .map(|placed| match placed {
                Placed::Listed { at, worktree } => (worktree.id.clone(), at, Some(worktree.clone())),
                Placed::Kept { id, at } => (id.clone(), at, None),
            })
            .collect();
        let mut previous = std::mem::take(&mut self.branches);
        let mut branches: Vec<BranchUnit> = (placed.into_iter())
            .filter_map(|(id, host, listed)| {
                let was = (previous.iter().position(|unit| unit.id == id))
                    .map(|at| previous.remove(at));
                match (was, listed) {
                    (Some(unit), Some(listed)) => Some(unit.reported(host, &listed)),
                    (None, Some(listed)) => Some(BranchUnit::listed(host, &listed)),
                    (unit, None) => unit,
                }
            })
            .collect();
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
