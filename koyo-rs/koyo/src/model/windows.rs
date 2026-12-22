//! Which window holds what. The main window lists everything; a tab, a whole worktree or a whole
//! project the person tore off a window is held by a window of its own, which lists only that
//! project, or that worktree of it, and a loose page by one that lists no project, only the loose
//! pages it holds; the window it came from goes on listing what it holds, dimmed, as every window
//! it came from in turn does: the main window, every one (`windows/tearing.rs`). Each window
//! chooses for itself what it shows: the worktree selected in each project, and the tab shown on
//! each worktree ([`PerWindow`]).

use super::{BranchUnit, Pane, Spot, TermRef, Workspace};
use crate::place::{Key, WorktreeId};

/// The window that holds a tab or a project.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Win {
    /// The main window, which lists every project and every tab.
    #[default]
    Main,
    /// The window a tab or a project was torn off into, by its number, which stays the same
    /// for as long as the window is open.
    Torn(u64),
}

impl Win {
    /// The number of the window torn off, for one that is.
    pub fn torn(self) -> Option<u64> {
        match self {
            Win::Torn(number) => Some(number),
            Win::Main => None,
        }
    }

    /// Whether this window, holding something, is a window torn off other than `by`: where `by`
    /// shows that it's open elsewhere.
    pub fn elsewhere_from(self, by: Win) -> bool {
        self != Win::Main && self != by
    }
}

/// A window torn off another: its number, the project it lists, by its key, none for a window a
/// loose page was torn off into, what of it it holds whole, and the window it was torn off, which
/// what it holds goes back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Torn {
    pub number: u64,
    pub project: Option<Key>,
    pub whole: Whole,
    pub from: Win,
}

/// What a window torn off holds whole, with every tab on it, besides the tabs it holds alone:
/// nothing, its project, or a worktree of it, by its id, whatever host it's on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whole {
    Tabs,
    Project,
    Checkout(WorktreeId),
}

/// A value each window chooses for itself: the main window's always, a torn-off window's once
/// it chose one, the main window's standing in for it until then.
#[derive(Clone, Debug)]
pub(super) struct PerWindow<T> {
    main: T,
    torn: Vec<(u64, T)>,
}

impl<T: Copy> PerWindow<T> {
    /// `main` for the main window, and nothing yet for any other.
    pub(super) fn new(main: T) -> Self {
        PerWindow {
            main,
            torn: Vec::new(),
        }
    }

    /// What `by` chose, or the main window's while it chose nothing.
    pub(super) fn get(&self, by: Win) -> T {
        self.chosen(by).unwrap_or(self.main)
    }

    /// What `by` chose itself: the main window always has.
    pub(super) fn chosen(&self, by: Win) -> Option<T> {
        match by {
            Win::Main => Some(self.main),
            Win::Torn(number) => (self.torn.iter())
                .find(|(torn, _)| *torn == number)
                .map(|(_, value)| *value),
        }
    }

    /// `by` chooses `value`.
    pub(super) fn set(&mut self, by: Win, value: T) {
        match by {
            Win::Main => self.main = value,
            Win::Torn(number) => match self.torn.iter_mut().find(|(torn, _)| *torn == number) {
                Some((_, chosen)) => *chosen = value,
                None => self.torn.push((number, value)),
            },
        }
    }

    /// What every window chose, each to change as what it's chosen among changes.
    pub(super) fn each_mut(&mut self) -> impl Iterator<Item = &mut T> {
        std::iter::once(&mut self.main).chain(self.torn.iter_mut().map(|(_, value)| value))
    }

    /// The window torn off with `number` closed: what it chose goes with it.
    pub(super) fn forget(&mut self, number: u64) {
        self.torn.retain(|(torn, _)| *torn != number);
    }
}

impl Workspace {
    /// The windows torn off the main window, in the order they were.
    pub fn torn_windows(&self) -> &[Torn] {
        &self.torn
    }

    /// The window torn off with `number`, while it's open.
    pub fn torn_window(&self, number: u64) -> Option<&Torn> {
        self.torn.iter().find(|torn| torn.number == number)
    }

    /// The window holding the tab at `spot`: a pinned page is the main window's.
    pub fn holder_of(&self, spot: Spot) -> Win {
        match spot {
            Spot::Checkout(project, branch, at) => (self.projects.get(project))
                .and_then(|project| project.branches.get(branch)?.held(at))
                .unwrap_or_default(),
            Spot::Loose(_, key) => self.loose_holder(key).unwrap_or_default(),
            Spot::Pinned => Win::Main,
        }
    }

    /// Whether window `by` lists the tab at `spot`, to show: the main window lists every tab, and
    /// a window torn off the ones it holds.
    pub fn lists(&self, by: Win, spot: Spot) -> bool {
        by == Win::Main || self.holder_of(spot) == by
    }

    /// Whether window `by` shows the tab at `spot` among its rows: as its own, or, dimmed, held by
    /// a window torn off it ([`Workspace::within`]). The main window shows every one.
    pub fn shows(&self, by: Win, spot: Spot) -> bool {
        self.within(self.holder_of(spot), by)
    }

    /// Whether window `win` is `of`, or was torn off it, or off a window torn off it, and so on:
    /// every window is the main window's.
    pub fn within(&self, win: Win, of: Win) -> bool {
        let mut at = win;
        loop {
            if at == of {
                return true;
            }
            let Win::Torn(number) = at else {
                return false;
            };
            at = self.torn_window(number).map_or(Win::Main, |torn| torn.from);
        }
    }

    /// Whether window `by` holds the tab pane `pane` is in: the main window holds a pinned page's,
    /// and a pane no tab has, and every pane while no window is torn off.
    pub fn holds_pane(&self, by: Win, pane: u64) -> bool {
        if self.torn.is_empty() {
            return by == Win::Main;
        }
        self.spot_of(pane)
            .map_or(by == Win::Main, |spot| self.holder_of(spot) == by)
    }

    /// Whether window `by` holds the tab of the pane holding terminal `terminal`, as
    /// [`Workspace::holds_pane`] says of its pane.
    pub fn holds_terminal(&self, by: Win, terminal: &TermRef) -> bool {
        if self.torn.is_empty() {
            return by == Win::Main;
        }
        self.holder_of_pane(|pane| pane.holds_terminal(terminal)) == by
    }

    /// The window holding the tab of the first pane on a checkout that is `found`: the main window
    /// when there's none.
    pub fn holder_of_pane(&self, found: impl Fn(&Pane) -> bool) -> Win {
        self.find_pane(found).map_or(Win::Main, |((project, branch, tab), _)| {
            self.holder_of(Spot::Checkout(project, branch, tab))
        })
    }

    /// The window holding the project at `project` whole: one it was torn off into, or else the
    /// main window.
    pub fn project_holder(&self, project: usize) -> Win {
        let Some(key) = self.projects.get(project).map(|held| &held.key) else {
            return Win::Main;
        };
        self.holding(|torn| torn.whole == Whole::Project && torn.project.as_ref() == Some(key))
    }

    /// The window holding the worktree at `(project, branch)` whole: one it was torn off into, or
    /// the one holding its project whole, or else the main window.
    pub fn unit_holder(&self, project: usize, branch: usize) -> Win {
        let id = self.unit(project, branch).map(|unit| &unit.id);
        let own = id.map(|id| {
            self.holding(|torn| matches!(&torn.whole, Whole::Checkout(held) if held == id))
        });
        match own {
            Some(own @ Win::Torn(_)) => own,
            _ => self.project_holder(project),
        }
    }

    /// The window torn off that `holds`, or else the main window.
    fn holding(&self, holds: impl Fn(&Torn) -> bool) -> Win {
        (self.torn.iter().find(|torn| holds(torn))).map_or(Win::Main, |torn| Win::Torn(torn.number))
    }

    /// The places of the worktrees of the project at `project` window `by` lists: the one it
    /// holds whole alone, a window torn off with a worktree; every one, any other.
    pub fn branches_listed(&self, by: Win, project: usize) -> Vec<usize> {
        let units = (self.projects.get(project)).map_or(&[][..], |held| &held.branches);
        let alone = (by.torn()).and_then(|number| match &self.torn_window(number)?.whole {
            Whole::Checkout(id) => Some(id),
            Whole::Tabs | Whole::Project => None,
        });
        match alone {
            Some(id) => (units.iter().position(|unit| unit.id == *id))
                .into_iter()
                .collect(),
            None => (0..units.len()).collect(),
        }
    }

    /// Whether the tab at `spot` is all the window holding it holds, a window torn off: it closes
    /// once that tab comes back.
    pub fn holds_alone(&self, spot: Spot) -> bool {
        let Some(number) = self.holder_of(spot).torn() else {
            return false;
        };
        let whole = (self.torn_window(number)).is_some_and(|torn| torn.whole != Whole::Tabs);
        !whole && self.tabs_held(Win::Torn(number)) == 1
    }

    /// Whether the window torn off with `number` holds anything: its project or a worktree that's
    /// still there, a tab, or a loose page.
    pub fn holds_any(&self, number: u64) -> bool {
        let Some(torn) = self.torn_window(number) else {
            return false;
        };
        let whole = match &torn.whole {
            Whole::Tabs => false,
            Whole::Project => {
                (torn.project.as_ref()).is_some_and(|key| self.project_index(key).is_some())
            }
            Whole::Checkout(id) => self.unit_of(id).is_some(),
        };
        whole || self.tabs_held(Win::Torn(number)) > 0
    }

    /// How many tabs window `by` holds: checkouts' tabs and loose pages.
    fn tabs_held(&self, by: Win) -> usize {
        let units = self.projects.iter().flat_map(|project| &project.branches);
        let tabs: usize = units
            .map(|unit| unit.holders().iter().filter(|held| **held == by).count())
            .sum();
        tabs + self.loose_held(by)
    }
}

mod tearing;
#[cfg(test)]
mod tests;
