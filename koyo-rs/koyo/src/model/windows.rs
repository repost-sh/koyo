//! Which window holds what. The main window lists everything; a tab or a whole project the person
//! tore off it is held by a window of its own, which lists only that project, and the main window
//! goes on listing what it holds, dimmed. Each window chooses for itself what it shows: the
//! worktree selected in each project, and the tab shown on each worktree ([`PerWindow`]).

use std::path::PathBuf;

use super::{Spot, Workspace};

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
        let whole = self.projects.iter().any(|project| project.held == by);
        let units = self.projects.iter().flat_map(|project| &project.branches);
        let tabs: usize = units
            .map(|unit| unit.holders().iter().filter(|held| **held == by).count())
            .sum();
        !whole && tabs == 1
    }

    /// Whether the window torn off with `number` holds anything: a project, or a tab.
    pub fn holds_any(&self, number: u64) -> bool {
        let by = Win::Torn(number);
        (self.projects.iter()).any(|project| {
            project.held == by || (project.branches.iter()).any(|unit| unit.holders().contains(&by))
        })
    }

    /// The number the next window torn off goes by: one no window open has.
    fn next_torn(&self) -> u64 {
        self.torn.iter().map(|torn| torn.number).max().unwrap_or(0) + 1
    }

    /// Tears the tab at `(project, branch, tab)` off into a window of its own, which shows it:
    /// the window's number, unless there's no such tab or its project is torn off already.
    pub fn tear_tab(&mut self, (project, branch, at): (usize, usize, usize)) -> Option<u64> {
        let number = self.next_torn();
        let held = self.projects.get(project)?;
        if held.held != Win::Main || self.tab((project, branch, at)).is_none() {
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

    /// Opens again, as the app comes back, a window torn off the main window that lists the
    /// project at `project`, and holds it with every tab on it now if `whole`: the number it goes
    /// by now, unless there's no such project, or it's to hold the project and another window
    /// does.
    pub fn reopen_torn(&mut self, project: usize, whole: bool) -> Option<u64> {
        if whole {
            return self.torn_with_project(project);
        }
        let number = self.next_torn();
        let path = self.projects.get(project)?.path.clone();
        self.torn.push(Torn {
            number,
            project: path,
        });
        Some(number)
    }

    /// A window torn off from now on, holding the project at `project` and every tab on it: its
    /// number, unless there's no such project or it's torn off already.
    fn torn_with_project(&mut self, project: usize) -> Option<u64> {
        let number = self.next_torn();
        let by = Win::Torn(number);
        let held = self.projects.get_mut(project)?;
        if held.held != Win::Main {
            return None;
        }
        held.held = by;
        for unit in &mut held.branches {
            for at in 0..unit.tabs().len() {
                unit.hold(at, by);
            }
        }
        let path = held.path.clone();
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
mod tests {
    use super::{PerWindow, Win};
    use crate::model::Spot;
    use crate::model::tests::{chat, workspace};

    /// The titles of the tabs `by` lists on the main checkout, and of the one it shows.
    fn listed(workspace: &crate::model::Workspace, by: Win) -> (Vec<String>, Option<String>) {
        let unit = &workspace.projects[0].branches[0];
        let titles = (unit.tabs().iter().enumerate())
            .filter(|(at, _)| workspace.lists(by, Spot::Checkout(0, 0, *at)))
            .map(|(_, tab)| tab.first().title.to_string())
            .collect();
        let shown = (workspace.tab_shown(by)).map(|tab| tab.first().title.to_string());
        (titles, shown)
    }

    #[test]
    fn a_tab_torn_off_is_listed_by_both_windows_and_shown_by_each_as_it_chooses() {
        let mut workspace = workspace(&[]);
        for title in ["a", "b", "c"] {
            workspace.push_tab(Win::Main, chat(title));
        }
        let number = workspace.tear_tab((0, 0, 1)).expect("a window of its own");
        let torn = Win::Torn(number);
        assert_eq!(workspace.holder_of(Spot::Checkout(0, 0, 1)), torn);
        assert_eq!(
            listed(&workspace, torn),
            (vec!["b".into()], Some("b".into()))
        );
        assert_eq!(
            listed(&workspace, Win::Main).1.as_deref(),
            Some("c"),
            "as it was"
        );
        workspace.push_tab(torn, chat("d"));
        assert_eq!(
            listed(&workspace, torn),
            (vec!["b".into(), "d".into()], Some("d".into()))
        );
        assert_eq!(
            listed(&workspace, Win::Main).0,
            ["a", "b", "c", "d"],
            "it lists them all"
        );
        assert_eq!(listed(&workspace, Win::Main).1.as_deref(), Some("c"));
        let unit = workspace.branch_mut(Win::Main).expect("the main checkout");
        unit.move_tab(Win::Main, 0, 3);
        assert_eq!(
            listed(&workspace, torn).1.as_deref(),
            Some("d"),
            "moves by the main window"
        );
        assert_eq!(listed(&workspace, Win::Main).1.as_deref(), Some("a"));
    }

    #[test]
    fn a_window_closed_gives_back_what_it_held_where_it_was() {
        let mut workspace = workspace(&[]);
        for title in ["a", "b"] {
            workspace.push_tab(Win::Main, chat(title));
        }
        let number = workspace.tear_tab((0, 0, 0)).expect("a window of its own");
        workspace.push_tab(Win::Torn(number), chat("c"));
        assert!(workspace.holds_any(number));
        workspace.forget_window(number);
        assert!(workspace.torn_windows().is_empty());
        assert!(!workspace.holds_any(number));
        let unit = &workspace.projects[0].branches[0];
        assert!(unit.holders().iter().all(|held| *held == Win::Main));
        assert_eq!(listed(&workspace, Win::Main).0, ["a", "b", "c"]);
    }

    #[test]
    fn a_tab_restored_shows_in_the_main_window_and_its_window_holds_nothing() {
        let mut workspace = workspace(&[]);
        for title in ["a", "b"] {
            workspace.push_tab(Win::Main, chat(title));
        }
        let number = workspace.tear_tab((0, 0, 0)).expect("a window of its own");
        assert!(workspace.restore_to_main((0, 0, 0)));
        assert!(!workspace.restore_to_main((0, 0, 0)), "back already");
        assert_eq!(listed(&workspace, Win::Main).1.as_deref(), Some("a"));
        assert!(!workspace.holds_any(number), "its window holds nothing");
    }

    #[test]
    fn a_project_torn_off_takes_every_tab_on_it_and_a_window_holding_one_holds_nothing() {
        let mut workspace = workspace(&["feature"]);
        for title in ["a", "b"] {
            workspace.push_tab(Win::Main, chat(title));
        }
        let tab = workspace.tear_tab((0, 0, 1)).expect("a window of its own");
        let project = workspace.tear_project(0).expect("a window of its own");
        assert_eq!(workspace.projects[0].held(), Win::Torn(project));
        assert!(
            !workspace.holds_any(tab),
            "its only tab went with the project"
        );
        assert_eq!(listed(&workspace, Win::Torn(project)).0, ["a", "b"]);
        assert_eq!(workspace.active_project(Win::Torn(project)), Some(0));
        assert!(
            workspace.tear_tab((0, 0, 0)).is_none(),
            "its tabs go with it"
        );
        assert!(workspace.restore_project_to_main(0));
        assert_eq!(workspace.projects[0].held(), Win::Main);
        let left: Vec<u64> = workspace
            .torn_windows()
            .iter()
            .map(|torn| torn.number)
            .collect();
        assert_eq!(
            left,
            [tab],
            "the window that held nothing, for the app to close"
        );
    }

    #[test]
    fn a_torn_window_sees_the_main_windows_choice_until_it_makes_its_own() {
        let mut chosen = PerWindow::new(1);
        assert_eq!(chosen.get(Win::Torn(4)), 1);
        assert_eq!(chosen.chosen(Win::Torn(4)), None);
        chosen.set(Win::Torn(4), 3);
        assert_eq!((chosen.get(Win::Main), chosen.get(Win::Torn(4))), (1, 3));
        for value in chosen.each_mut() {
            *value += 1;
        }
        assert_eq!((chosen.get(Win::Main), chosen.get(Win::Torn(4))), (2, 4));
        chosen.forget(4);
        assert_eq!(chosen.chosen(Win::Torn(4)), None);
    }
}
