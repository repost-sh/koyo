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

    /// Whether this window, holding something, is a window torn off other than `by`: where `by`
    /// shows that it's open elsewhere.
    pub fn elsewhere_from(self, by: Win) -> bool {
        self != Win::Main && self != by
    }
}

/// A window torn off the main window: its number, the project it lists, by its main checkout's
/// folder, and what of it it holds whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Torn {
    pub number: u64,
    pub project: PathBuf,
    pub whole: Whole,
}

/// What a window torn off holds whole, with every tab on it, besides the tabs it holds alone:
/// nothing, its project, or a worktree of it, by its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whole {
    Tabs,
    Project,
    Checkout(PathBuf),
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

    /// The window holding the project at `project` whole: one it was torn off into, or else the
    /// main window.
    pub fn project_holder(&self, project: usize) -> Win {
        let Some(path) = self.projects.get(project).map(|held| &held.path) else {
            return Win::Main;
        };
        self.holding(|torn| torn.whole == Whole::Project && torn.project == *path)
    }

    /// The window holding the worktree at `(project, branch)` whole: the one holding its project
    /// whole, or one it was torn off into, or else the main window.
    pub fn unit_holder(&self, project: usize, branch: usize) -> Win {
        let whole = self.project_holder(project);
        if whole != Win::Main {
            return whole;
        }
        let Some(path) = self.unit(project, branch).map(|unit| &unit.worktree.path) else {
            return Win::Main;
        };
        self.holding(|torn| matches!(&torn.whole, Whole::Checkout(at) if at == path))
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
            Whole::Checkout(path) => Some(path),
            Whole::Tabs | Whole::Project => None,
        });
        match alone {
            Some(path) => (units.iter().position(|unit| unit.worktree.path == *path))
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
    /// still there, or a tab.
    pub fn holds_any(&self, number: u64) -> bool {
        let Some(torn) = self.torn_window(number) else {
            return false;
        };
        let whole = match &torn.whole {
            Whole::Tabs => false,
            Whole::Project => self.project_index(&torn.project).is_some(),
            Whole::Checkout(path) => self.unit_at(path).is_some(),
        };
        whole || self.tabs_held(Win::Torn(number)) > 0
    }

    /// How many tabs window `by` holds.
    fn tabs_held(&self, by: Win) -> usize {
        let units = self.projects.iter().flat_map(|project| &project.branches);
        units
            .map(|unit| unit.holders().iter().filter(|held| **held == by).count())
            .sum()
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
        let tab = self.unit(project, branch)?.tabs().get(at);
        if tab.is_none() || self.unit_holder(project, branch) != Win::Main {
            return None;
        }
        let number = self.torn_with(project, Whole::Tabs)?;
        let by = Win::Torn(number);
        self.unit_mut(project, branch)?.hold(at, by);
        self.select_tab(by, project, branch, at);
        Some(number)
    }

    /// Tears the project at `project` off into a window of its own, with every tab on it, those
    /// another window held among them: the window's number, unless there's no such project or
    /// it's torn off already. The window selects the worktree and shows the tabs the main window
    /// did.
    pub fn tear_project(&mut self, project: usize) -> Option<u64> {
        let number = self.torn_with(project, Whole::Project)?;
        let by = Win::Torn(number);
        let held = &mut self.projects[project];
        held.active_branch
            .set(by, held.active_branch.get(Win::Main));
        for unit in &mut held.branches {
            unit.show_as_main(by);
        }
        Some(number)
    }

    /// Tears the worktree at `branch` of `project` off into a window of its own, with every tab
    /// on it, those another window held among them: the window's number, unless there's no such
    /// worktree, or it or its project is torn off already. The window selects it and shows the
    /// tab the main window did.
    pub fn tear_worktree(&mut self, (project, branch): (usize, usize)) -> Option<u64> {
        let path = self.unit(project, branch)?.worktree.path.clone();
        let number = self.torn_with(project, Whole::Checkout(path))?;
        let by = Win::Torn(number);
        let held = &mut self.projects[project];
        held.active_branch.set(by, branch);
        held.branches[branch].show_as_main(by);
        Some(number)
    }

    /// Opens again, as the app comes back, a window torn off the main window that lists the
    /// project at `project` and holds what `whole` says, with every tab on it, now: the number it
    /// goes by now, unless there's no such project or worktree, or another window holds it.
    pub fn reopen_torn(&mut self, project: usize, whole: Whole) -> Option<u64> {
        self.torn_with(project, whole)
    }

    /// A window torn off from now on, listing the project at `project` and holding what `whole`
    /// says with every tab on it: its number, unless there's no such project or worktree of it,
    /// or another window holds it whole already. Torn off whole, the project takes along the
    /// worktrees of it windows held, which hold them no more.
    fn torn_with(&mut self, project: usize, whole: Whole) -> Option<u64> {
        let path = self.projects.get(project)?.path.clone();
        let held = match &whole {
            Whole::Tabs => Win::Main,
            Whole::Project => self.project_holder(project),
            Whole::Checkout(at) => {
                let (found, branch) = self.unit_at(at).filter(|(found, _)| *found == project)?;
                self.unit_holder(found, branch)
            }
        };
        if held != Win::Main {
            return None;
        }
        let number = self.next_torn();
        let by = Win::Torn(number);
        if whole == Whole::Project {
            for torn in self.torn.iter_mut().filter(|torn| torn.project == path) {
                torn.whole = Whole::Tabs;
            }
        }
        let taken = |unit: &BranchUnit| match &whole {
            Whole::Tabs => false,
            Whole::Project => true,
            Whole::Checkout(at) => unit.worktree.path == *at,
        };
        for unit in (self.projects[project].branches.iter_mut()).filter(|unit| taken(unit)) {
            unit.hold_every(by);
        }
        self.torn.push(Torn {
            number,
            project: path,
            whole,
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
    /// selects it; the window that held it holds nothing then, and closes. False when no window
    /// torn off holds it.
    pub fn restore_project_to_main(&mut self, project: usize) -> bool {
        let Some(number) = self.project_holder(project).torn() else {
            return false;
        };
        self.give_back(number);
        self.show_project(project);
        true
    }

    /// Brings the worktree at `(project, branch)`, and every tab on it, back to the main window,
    /// which selects it; the window that held it holds nothing then, and closes. False when no
    /// window torn off holds it whole.
    pub fn restore_worktree_to_main(&mut self, (project, branch): (usize, usize)) -> bool {
        let Some(number) = self.unit_holder(project, branch).torn() else {
            return false;
        };
        self.give_back(number);
        self.select_branch(Win::Main, project, branch);
        true
    }

    /// Everything the window torn off with `number` holds is the main window's again, where it
    /// was: the window holds nothing.
    fn give_back(&mut self, number: u64) {
        let by = Win::Torn(number);
        if let Some(torn) = self.torn.iter_mut().find(|torn| torn.number == number) {
            torn.whole = Whole::Tabs;
        }
        for unit in self
            .projects
            .iter_mut()
            .flat_map(|project| &mut project.branches)
        {
            let held: Vec<usize> = (unit.holders().iter().enumerate())
                .filter_map(|(at, holder)| (*holder == by).then_some(at))
                .collect();
            for at in held {
                unit.hold(at, Win::Main);
            }
        }
    }

    /// The window torn off with `number` closed: everything it held is the main window's again,
    /// where it was, and what it chose goes with it.
    pub fn forget_window(&mut self, number: u64) {
        self.give_back(number);
        self.torn.retain(|torn| torn.number != number);
        for project in &mut self.projects {
            project.active_branch.forget(number);
            for unit in &mut project.branches {
                unit.forget(number);
            }
        }
    }
}

#[cfg(test)]
mod tests;
