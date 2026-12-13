//! Which window holds what. The main window lists everything; a tab, a whole worktree or a whole
//! project the person tore off it is held by a window of its own, which lists only that project,
//! or that worktree of it, and the main window goes on listing what it holds, dimmed. Each window
//! chooses for itself what it shows: the worktree selected in each project, and the tab shown on
//! each worktree ([`PerWindow`]).

use std::path::PathBuf;

use super::{BranchUnit, Spot, Workspace};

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
}

/// A window torn off the main window: its number and the project it lists, the main checkout's
/// folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Torn {
    pub number: u64,
    pub project: PathBuf,
}

/// What a window torn off holds besides the tabs it holds: nothing, its project whole, or a
/// worktree of it whole, by its place, each with every tab on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Tabs,
    Project,
    Checkout(usize),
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

    /// The window holding the tab at `spot`: a pinned or a loose page is the main window's.
    pub fn holder_of(&self, spot: Spot) -> Win {
        match spot {
            Spot::Checkout(project, branch, at) => (self.projects.get(project))
                .and_then(|project| project.branches.get(branch)?.held(at))
                .unwrap_or_default(),
            Spot::Pinned | Spot::Loose(_) => Win::Main,
        }
    }

    /// Whether window `by` lists the tab at `spot`: the main window lists every tab, and a
    /// window torn off the ones it holds.
    pub fn lists(&self, by: Win, spot: Spot) -> bool {
        by == Win::Main || self.holder_of(spot) == by
    }

    /// Whether window `by` holds the tab pane `pane` is in: the main window holds a pinned or a
    /// loose page's, and a pane no tab has, and every pane while no window is torn off.
    pub fn holds_pane(&self, by: Win, pane: u64) -> bool {
        if self.torn.is_empty() {
            return by == Win::Main;
        }
        self.spot_of(pane)
            .map_or(by == Win::Main, |spot| self.holder_of(spot) == by)
    }

    /// Whether window `by` holds the tab terminal `terminal` is shown in, as
    /// [`Workspace::holds_pane`] says of its pane.
    pub fn holds_terminal(&self, by: Win, terminal: u64) -> bool {
        if self.torn.is_empty() {
            return by == Win::Main;
        }
        let found = self.find_pane(|pane| pane.terminal() == Some(terminal));
        found.map_or(by == Win::Main, |((project, branch, tab), _)| {
            self.holder_of(Spot::Checkout(project, branch, tab)) == by
        })
    }

    /// Whether the tab at `spot` is all the window holding it holds, a window torn off: it closes
    /// once that tab comes back.
    pub fn holds_alone(&self, spot: Spot) -> bool {
        let Some(number) = self.holder_of(spot).torn() else {
            return false;
        };
        let by = Win::Torn(number);
        let units = || self.projects.iter().flat_map(|project| &project.branches);
        let whole = self.projects.iter().any(|project| project.held == by)
            || units().any(|unit| unit.holder() == by);
        let tabs: usize = units()
            .map(|unit| unit.holders().iter().filter(|held| **held == by).count())
            .sum();
        !whole && tabs == 1
    }

    /// Whether the window torn off with `number` holds anything: a project, a worktree, or a
    /// tab.
    pub fn holds_any(&self, number: u64) -> bool {
        let by = Win::Torn(number);
        (self.projects.iter()).any(|project| {
            project.held == by
                || (project.branches.iter())
                    .any(|unit| unit.holder() == by || unit.holders().contains(&by))
        })
    }

    /// The number the next window torn off goes by: one no window torn off before had, so what
    /// was meant for one that closed never reaches another.
    fn next_torn(&mut self) -> u64 {
        self.torn_count += 1;
        self.torn_count
    }

    /// Tears the tab at `(project, branch, tab)` off into a window of its own, which shows it:
    /// the window's number, unless there's no such tab or its worktree or its project is torn
    /// off already.
    pub fn tear_tab(&mut self, (project, branch, at): (usize, usize, usize)) -> Option<u64> {
        let number = self.next_torn();
        let held = self.projects.get(project)?;
        let unit = held.branches.get(branch)?;
        if held.held != Win::Main || unit.holder() != Win::Main || unit.tabs().get(at).is_none() {
            return None;
        }
        let path = held.path.clone();
        let by = Win::Torn(number);
        self.unit_mut(project, branch)?.hold(at, by);
        self.torn.push(Torn {
            number,
            project: path,
        });
        self.select_tab(by, project, branch, at);
        Some(number)
    }

    /// Tears the project at `project` off into a window of its own, with every tab on it, those
    /// another window held among them: the window's number, unless there's no such project or
    /// it's torn off already. The window selects the worktree and shows the tabs the main window
    /// did.
    pub fn tear_project(&mut self, project: usize) -> Option<u64> {
        let number = self.torn_with_project(project)?;
        let by = Win::Torn(number);
        let held = &mut self.projects[project];
        held.active_branch
            .set(by, held.active_branch.get(Win::Main));
        for unit in &mut held.branches {
            if let Some(shown) = unit.shown(Win::Main) {
                unit.show(by, shown);
            }
        }
        Some(number)
    }

    /// Tears the worktree at `branch` of `project` off into a window of its own, with every tab
    /// on it, those another window held among them: the window's number, unless there's no such
    /// worktree, or it or its project is torn off already. The window selects it and shows the
    /// tab the main window did.
    pub fn tear_worktree(&mut self, (project, branch): (usize, usize)) -> Option<u64> {
        let number = self.torn_with_checkout(project, branch)?;
        let by = Win::Torn(number);
        let held = &mut self.projects[project];
        held.active_branch.set(by, branch);
        let unit = &mut held.branches[branch];
        if let Some(shown) = unit.shown(Win::Main) {
            unit.show(by, shown);
        }
        Some(number)
    }

    /// Opens again, as the app comes back, a window torn off the main window that lists the
    /// project at `project` and holds what `holds` says, with every tab on it, now: the number it
    /// goes by now, unless there's no such project or worktree, or it's to hold one another
    /// window does.
    pub fn reopen_torn(&mut self, project: usize, holds: Holds) -> Option<u64> {
        match holds {
            Holds::Project => return self.torn_with_project(project),
            Holds::Checkout(branch) => return self.torn_with_checkout(project, branch),
            Holds::Tabs => {}
        }
        let number = self.next_torn();
        let path = self.projects.get(project)?.path.clone();
        self.torn.push(Torn {
            number,
            project: path,
        });
        Some(number)
    }

    /// A window torn off from now on, holding the project at `project` and every worktree and tab
    /// on it: its number, unless there's no such project or it's torn off already.
    fn torn_with_project(&mut self, project: usize) -> Option<u64> {
        let number = self.next_torn();
        let by = Win::Torn(number);
        let held = self.projects.get_mut(project)?;
        if held.held != Win::Main {
            return None;
        }
        held.held = by;
        for unit in &mut held.branches {
            unit.hold_whole(by);
        }
        let path = held.path.clone();
        self.torn.push(Torn {
            number,
            project: path,
        });
        Some(number)
    }

    /// A window torn off from now on, holding the worktree at `branch` of `project` and every tab
    /// on it: its number, unless there's no such worktree, or it or its project is torn off
    /// already.
    fn torn_with_checkout(&mut self, project: usize, branch: usize) -> Option<u64> {
        let number = self.next_torn();
        let held = self.projects.get_mut(project)?;
        let path = held.path.clone();
        let unit = held.branches.get_mut(branch)?;
        if held.held != Win::Main || unit.holder() != Win::Main {
            return None;
        }
        unit.hold_whole(Win::Torn(number));
        self.torn.push(Torn {
            number,
            project: path,
        });
        Some(number)
    }

    /// Brings the tab at `(project, branch, tab)` back to the main window, which shows it.
    /// False when there's no such tab, or the main window holds it already.
    pub fn restore_to_main(&mut self, (project, branch, at): (usize, usize, usize)) -> bool {
        let Some(unit) = self.unit_mut(project, branch) else {
            return false;
        };
        if unit.held(at).is_none_or(|held| held == Win::Main) {
            return false;
        }
        unit.hold(at, Win::Main);
        self.select_tab(Win::Main, project, branch, at);
        true
    }

    /// Brings the project at `project`, and every tab on it, back to the main window, which
    /// selects it. False when there's no such project, or the main window holds it already.
    pub fn restore_project_to_main(&mut self, project: usize) -> bool {
        let Some(held) = self.projects.get(project).map(|project| project.held) else {
            return false;
        };
        let Some(number) = held.torn() else {
            return false;
        };
        self.forget_window(number);
        self.show_project(project);
        true
    }

    /// Brings the worktree at `branch` of `project`, and every tab on it, back to the main
    /// window, which selects it. False when there's no such worktree, or no window torn off holds
    /// it whole.
    pub fn restore_worktree_to_main(&mut self, (project, branch): (usize, usize)) -> bool {
        let held = self.unit(project, branch).map(BranchUnit::holder);
        let Some(number) = held.and_then(Win::torn) else {
            return false;
        };
        self.forget_window(number);
        self.select_branch(Win::Main, project, branch);
        true
    }

    /// The window torn off with `number` closed: everything it held is the main window's again,
    /// where it was, and what it chose goes with it.
    pub fn forget_window(&mut self, number: u64) {
        let by = Win::Torn(number);
        self.torn.retain(|torn| torn.number != number);
        for project in &mut self.projects {
            if project.held == by {
                project.held = Win::Main;
            }
            project.active_branch.forget(number);
            for unit in &mut project.branches {
                let held: Vec<usize> = (unit.holders().iter().enumerate())
                    .filter_map(|(at, holder)| (*holder == by).then_some(at))
                    .collect();
                for at in held {
                    unit.hold(at, Win::Main);
                }
                unit.forget(number);
            }
        }
    }
}

#[cfg(test)]
mod tests;
