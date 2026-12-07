//! A project of the window (`docs/hosts.md` 3.1): its key, its name, and what each host that
//! holds it has of it, its checkouts beside.

use gpui_kit::SharedString;

use super::BranchUnit;
use crate::place::{HostId, Key, Seat};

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
}

impl Part {
    fn at(seat: Seat) -> Self {
        Part {
            seat,
            error: None,
            read: 0,
            user: None,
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

    /// Lets go of what `host` held of it: its part and its checkouts there, the selected one
    /// moving to the main checkout left. False, and as it was, when no other host holds it.
    pub(super) fn let_go(&mut self, host: &HostId) -> bool {
        if !self.parts.let_go(host) {
            return false;
        }
        let selected = self.branch().map(|unit| unit.id.clone());
        self.branches.retain(|unit| unit.host != *host);
        self.reselect(selected);
        true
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
