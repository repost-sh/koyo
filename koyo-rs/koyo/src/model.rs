//! What the shell shows: the projects the user added, the checkouts git reports for each,
//! and the tabs open on each checkout: chats, terminals, pages, the checkout's Editor, files
//! shown as what they are, the agent desktop and devices.

use std::path::{Path, PathBuf};

use gpui_kit::SharedString;
use koyo_git::Worktree;

mod branch;
mod chats;
mod closed;
mod content;
mod entered;
mod front;
mod group;
mod kinds;
mod loose;
mod moves;
mod names;
mod page;
mod pane;
mod pinned;
mod settings_tab;
mod shape;
mod tab;
mod terminals;
mod visits;
mod windows;
pub use branch::BranchUnit;
pub(crate) use chats::{chat_title, titles_at_work};
pub use closed::{ClosedFrom, ClosedTab};
pub use content::{ChatPane, CliChatPane, Content, Device, ViewerFile};
pub use front::Front;
pub use kinds::{NewPane, PaneKind};
pub use loose::Loose;
pub use page::{Browser, Unloaded};
pub use pane::Pane;
pub use pinned::Pinned;
pub use settings_tab::SettingsTab;
pub use tab::{Edge, SPLIT_MIN, Split, SplitAxis, Tab};
pub use visits::{Located, Spot, Visited};
use windows::PerWindow;
pub use windows::{Holds, Torn, Win};

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// A git repository the user added, by its main checkout.
#[derive(Clone, Debug)]
pub struct Project {
    pub path: PathBuf,
    pub name: SharedString,
    /// Empty until git has been asked for them.
    pub branches: Vec<BranchUnit>,
    /// The worktree each window selected, by its place.
    active_branch: PerWindow<usize>,
    /// The window holding it and its tabs: the main window, unless the person tore it off.
    held: Win,
    /// Why its worktrees could not be read the last time they were asked for.
    pub error: Option<SharedString>,
    /// The number of the worktree listing shown, so an older one arriving late is ignored.
    pub read: u64,
    /// The GitHub user the person's own branches are prefixed with here, once git's listing
    /// said: what the sidebar leaves off their worktrees' names.
    pub user: Option<SharedString>,
}

/// What the project whose main checkout is at `path` is called in Koyo: its folder's name.
pub fn project_name(path: &Path) -> SharedString {
    path.file_name()
        .map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
        .into()
}

impl Project {
    fn new(path: PathBuf) -> Self {
        Project {
            name: project_name(&path),
            path,
            branches: Vec::new(),
            active_branch: PerWindow::new(0),
            held: Win::Main,
            error: None,
            read: 0,
            user: None,
        }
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

    /// The window holding it and its tabs.
    pub fn held(&self) -> Win {
        self.held
    }

    /// Whether a window other than `by` holds it whole: one it was torn off into. A window that a
    /// tab of it was torn off into lists it as its own, held as it is by the main window.
    pub fn held_elsewhere(&self, by: Win) -> bool {
        self.held != Win::Main && self.held != by
    }

    /// Whether window `by` lists the worktree at `branch`: a window torn off with a worktree
    /// lists that one alone, and every other window each of them.
    pub fn lists_branch(&self, by: Win, branch: usize) -> bool {
        let Win::Torn(_) = by else {
            return true;
        };
        let whole = |unit: &BranchUnit| unit.holder() == by;
        self.branches.get(branch).is_some_and(whole) || !self.branches.iter().any(whole)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Workspace {
    pub projects: Vec<Project>,
    /// The project selected, by its place; none while the window shows no project, as an empty
    /// space shows none (`docs/sidebar.md` 9): then `project()`, `branch()` and `shown_tab()`
    /// answer `None` everywhere, until a project is selected.
    active_project: Option<usize>,
    /// Tabs closed lately, the newest last.
    closed: Vec<ClosedTab>,
    /// The turn the tab shown last was stamped with: each tab shown after another takes the
    /// next.
    turn: u64,
    /// What the pane the person entered last was stamped with (`enter_pane`).
    entered: u64,
    /// The tabs of no checkout: the pinned pages, each space's loose ones and the Settings tab
    /// (`loose.rs`), which only the main window lists.
    apart: loose::Apart,
    /// The windows torn off the main window, in the order they were.
    torn: Vec<Torn>,
    /// How many windows were torn off since the app started: the number the last went by.
    torn_count: u64,
}

impl Workspace {
    /// The projects at `paths`, their worktrees not yet read.
    pub fn new(paths: &[PathBuf]) -> Self {
        Workspace {
            projects: paths.iter().cloned().map(Project::new).collect(),
            active_project: (!paths.is_empty()).then_some(0),
            closed: Vec::new(),
            turn: 0,
            entered: 0,
            apart: loose::Apart::default(),
            torn: Vec::new(),
            torn_count: 0,
        }
    }

    /// The project `by` shows: the one the main window selected, or the one a torn-off window
    /// lists.
    pub fn project(&self, by: Win) -> Option<&Project> {
        self.projects.get(self.active_project(by)?)
    }

    /// The place of the project `by` shows, if it shows one.
    pub fn active_project(&self, by: Win) -> Option<usize> {
        match by {
            Win::Main => self.active_project,
            Win::Torn(number) => self.project_index(&self.torn_window(number)?.project),
        }
    }

    /// The main window selects the project at `index`; with `None`, or a place past the list, it
    /// shows none. A torn-off window lists one project only.
    pub fn select_project(&mut self, index: Option<usize>) {
        self.active_project = index.filter(|&index| index < self.projects.len());
    }

    /// The worktree `by` selected in the project it shows.
    pub fn branch(&self, by: Win) -> Option<&BranchUnit> {
        self.project(by)?.branch(by)
    }

    /// The worktree `by` selected in the project it shows, to change.
    pub fn branch_mut(&mut self, by: Win) -> Option<&mut BranchUnit> {
        let at = self.active_project(by)?;
        let project = self.projects.get_mut(at)?;
        project.branches.get_mut(project.active_branch.get(by))
    }

    /// The project the checkout at `worktree` belongs to.
    pub fn project_of(&self, worktree: &Path) -> Option<&Project> {
        let (project, _) = self.unit_at(worktree)?;
        Some(&self.projects[project])
    }

    /// Where the checkout at `worktree` is, as `(project, branch)`.
    pub fn unit_at(&self, worktree: &Path) -> Option<(usize, usize)> {
        self.projects
            .iter()
            .enumerate()
            .find_map(|(project, held)| {
                let branch =
                    (held.branches.iter()).position(|unit| unit.worktree.path == worktree)?;
                Some((project, branch))
            })
    }

    pub fn project_index(&self, path: &Path) -> Option<usize> {
        self.projects
            .iter()
            .position(|project| project.path == path)
    }

    /// The main checkouts of the projects, in order, for the settings file.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.projects
            .iter()
            .map(|project| project.path.clone())
            .collect()
    }

    /// Adds the project at `path` unless it is already there, and the main window selects it.
    pub fn add_project(&mut self, path: PathBuf) -> usize {
        let index = self.project_index(&path).unwrap_or_else(|| {
            self.projects.push(Project::new(path));
            self.projects.len() - 1
        });
        self.active_project = Some(index);
        index
    }

    pub fn remove_project(&mut self, index: usize) {
        if index >= self.projects.len() {
            return;
        }
        let removed = self.projects.remove(index);
        self.torn.retain(|torn| torn.project != removed.path);
        self.active_project = self.active_project.and_then(|active| {
            if self.projects.is_empty() {
                None
            } else if active > index || active >= self.projects.len() {
                Some(active.saturating_sub(1))
            } else {
                Some(active)
            }
        });
    }

    /// Takes what git now reports for `project`, in `order` by the worktrees' folders, those it
    /// doesn't name after them in git's order (`docs/sidebar.md` 5). Checkouts it still has
    /// keep their tabs, and the selected one stays selected; if it went away, the main checkout
    /// is selected. Returns whether the project shows anything new: another worktree, one on
    /// another head, another order, or an error gone.
    pub fn set_worktrees(
        &mut self,
        project: usize,
        worktrees: Vec<Worktree>,
        order: &[PathBuf],
    ) -> bool {
        let project = &mut self.projects[project];
        let selected = project.selected_paths();
        let mut previous = std::mem::take(&mut project.branches);
        let shown: Vec<Worktree> = (previous.iter())
            .map(|unit| unit.worktree.clone())
            .collect();
        project.branches = worktrees
            .into_iter()
            .map(|worktree| {
                match previous
                    .iter()
                    .position(|unit| unit.worktree.path == worktree.path)
                {
                    Some(index) => previous.swap_remove(index).reported(worktree),
                    None => BranchUnit::new(worktree),
                }
            })
            .collect();
        if !order.is_empty() {
            project.branches.sort_by_cached_key(|unit| {
                let kept = order.iter().position(|path| *path == unit.worktree.path);
                kept.unwrap_or(order.len())
            });
        }
        project.reselect(selected);
        let listed = (project.branches.iter()).map(|unit| &unit.worktree);
        project.error.take().is_some() || !listed.eq(shown.iter())
    }

    pub fn set_error(&mut self, project: usize, error: impl Into<SharedString>) {
        let project = &mut self.projects[project];
        let error = error.into();
        if project.error.as_ref() != Some(&error) {
            log::warn!("couldn't read {}: {error}", project.path.display());
        }
        project.error = Some(error);
    }

    /// `by` selects the checkout at `path` in `project`, if git reported it.
    pub fn select_worktree(&mut self, by: Win, project: usize, path: &Path) -> bool {
        let Some(branch) = self.projects[project]
            .branches
            .iter()
            .position(|unit| unit.worktree.path == path)
        else {
            return false;
        };
        self.select_branch(by, project, branch);
        true
    }

    /// `by` selects the checkout at `branch` of `project`, whose tab shows in place of a pinned
    /// or a loose page in the main window.
    pub fn select_branch(&mut self, by: Win, project: usize, branch: usize) {
        if by == Win::Main {
            self.apart.leave();
            self.active_project = Some(project);
        }
        if let Some(project) = self.projects.get_mut(project) {
            project.active_branch.set(by, branch);
        }
    }

    /// `by` selects the checkout at `branch` of `project` and shows its tab at `tab`.
    pub fn select_tab(&mut self, by: Win, project: usize, branch: usize, tab: usize) {
        self.select_branch(by, project, branch);
        if let Some(unit) = self.branch_mut(by) {
            unit.show(by, tab);
        }
    }

    /// Closes the tab at `tab` on `branch` of `project`, handing it back.
    pub fn close_tab(&mut self, project: usize, branch: usize, tab: usize) -> Option<Tab> {
        self.projects[project].branches[branch].close(tab)
    }

    /// Opens a tab of `kind` on the checkout `by` selected, if there is one.
    pub fn new_tab(&mut self, by: Win, kind: NewPane) {
        self.push_tab(by, Tab::Single(Pane::new(kind)));
    }

    /// Opens `tab` on the checkout `by` selected, if there is one, held by `by`, and shows it
    /// there.
    pub fn push_tab(&mut self, by: Win, tab: Tab) {
        let Some(unit) = self.branch_mut(by) else {
            return;
        };
        unit.open(by, usize::MAX, tab);
        self.leave_apart_for(by);
    }

    /// Opens `tab` right after the tab `by` shows on the checkout it selected, or first when it
    /// has none, held by `by`, and shows it there.
    pub fn open_beside_shown(&mut self, by: Win, tab: Tab) {
        let Some(unit) = self.branch_mut(by) else {
            return;
        };
        unit.open(by, unit.shown(by).map_or(0, |shown| shown + 1), tab);
        self.leave_apart_for(by);
    }

    /// The main window leaves the Settings tab or the pinned or loose page it showed for the
    /// checkout's tab, when it's `by`: no other window lists them.
    fn leave_apart_for(&mut self, by: Win) {
        if by == Win::Main {
            self.apart.leave();
        }
    }

    /// Opens `tab` right after the tab at `(project, branch, at)`, held by the window holding
    /// that tab, without showing it.
    pub fn insert_tab_after(&mut self, (project, branch, at): (usize, usize, usize), tab: Tab) {
        let Some(unit) = self.unit_mut(project, branch) else {
            return;
        };
        let held = unit.held(at).unwrap_or_default();
        unit.insert(at + 1, tab, held);
    }

    /// The first pane that is `found`: where its tab is, as `(project, branch, tab)`, and
    /// the pane's id.
    pub fn find_pane(&self, found: impl Fn(&Pane) -> bool) -> Option<((usize, usize, usize), u64)> {
        self.everywhere().find_map(|visited| {
            let Spot::Checkout(project, branch, at) = visited.spot else {
                return None;
            };
            let pane = visited.tab.panes().into_iter().find(|pane| found(pane))?;
            Some(((project, branch, at), pane.id))
        })
    }

    /// Where the checkout `by` selected is, as `(project, branch)`, with or without a tab.
    pub fn selected_checkout(&self, by: Win) -> Option<(usize, usize)> {
        let project = self.project(by)?;
        project.branch(by)?;
        Some((self.active_project(by)?, project.active_branch.get(by)))
    }

    /// Where the tab `by` shows on the checkout it selected is, as `(project, branch, tab)`:
    /// the tab shown, unless a pinned or a loose page is (`pinned_shown`, `loose_shown`), or the
    /// Settings tab is over it. None while the checkout has no tab `by` lists.
    pub fn shown_tab(&self, by: Win) -> Option<(usize, usize, usize)> {
        let (project, branch) = self.selected_checkout(by)?;
        Some((project, branch, self.branch(by)?.shown(by)?))
    }

    pub fn unit(&self, project: usize, branch: usize) -> Option<&BranchUnit> {
        self.projects.get(project)?.branches.get(branch)
    }

    pub fn unit_mut(&mut self, project: usize, branch: usize) -> Option<&mut BranchUnit> {
        self.projects.get_mut(project)?.branches.get_mut(branch)
    }

    pub fn tab(&self, (project, branch, tab): (usize, usize, usize)) -> Option<&Tab> {
        let unit = self.projects.get(project)?.branches.get(branch)?;
        unit.tabs().get(tab)
    }

    pub fn tab_mut(&mut self, (project, branch, tab): (usize, usize, usize)) -> Option<&mut Tab> {
        self.unit_mut(project, branch)?.tabs_mut().get_mut(tab)
    }
}

#[cfg(test)]
pub(crate) mod tests;
