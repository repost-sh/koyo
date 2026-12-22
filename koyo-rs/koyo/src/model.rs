//! What the shell shows: the projects the user added, the checkouts git reports for each,
//! and the tabs open on each checkout: chats, terminals, pages, the checkout's Editor, files
//! shown as what they are, the agent desktop and devices.

use std::path::{Path, PathBuf};

use gpui_kit::SharedString;
#[cfg(test)]
use koyo_git::Worktree;

use crate::place::{HostId, Key, Listed, Seat, WorktreeId};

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
mod project;
mod settings_tab;
mod shape;
mod tab;
mod term_ref;
mod terminal_group;
mod terminals;
mod visits;
mod windows;
pub use branch::BranchUnit;
pub(crate) use chats::{chat_title, titles_at_work};
pub use closed::{Back, ClosedFrom, ClosedPane, ClosedTab};
#[cfg(test)]
pub use closed::KEPT;
pub use content::{ChatPane, CliChatPane, Content, Device, ViewerFile};
pub use front::Front;
pub use kinds::{NewPane, PaneKind};
pub use loose::Loose;
pub use page::{Browser, Unloaded};
pub use pane::Pane;
pub use pinned::Pinned;
pub use project::{Heard, Project};
pub use settings_tab::SettingsTab;
pub use tab::{Edge, SPLIT_MIN, Split, SplitAxis, Tab, Taken};
pub use term_ref::TermRef;
pub use terminal_group::{Grouped, TerminalGroup};
pub use visits::{Located, Spot, Visited};
pub use windows::{Torn, Whole, Win};

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

#[derive(Clone, Debug, Default)]
pub struct Workspace {
    pub projects: Vec<Project>,
    /// The project selected, by its place; none while the window shows no project, as an empty
    /// space shows none (`docs/sidebar.md` 9): then `project()`, `branch()` and `shown_tab()`
    /// answer `None` everywhere, until a project is selected.
    active_project: Option<usize>,
    /// Tabs and panes closed lately, the newest last, each by the number it's kept by.
    closed: Vec<(u64, closed::Kept)>,
    /// The number the close kept last was given.
    closes: u64,
    /// The turn the tab shown last was stamped with: each tab shown after another takes the
    /// next.
    turn: u64,
    /// What the pane the person entered last was stamped with (`enter_pane`).
    entered: u64,
    /// How many hosts' listings of worktrees were taken in (`set_worktrees`): the number of the
    /// latest.
    taken: u64,
    /// The tabs of no checkout: the pinned pages, each space's loose ones and the Settings tab
    /// (`loose.rs`), which only the main window lists.
    apart: loose::Apart,
    /// The windows torn off the main window, in the order they were.
    torn: Vec<Torn>,
    /// How many windows were torn off since the app started: the number the last went by.
    torn_count: u64,
}

impl Workspace {
    /// The project `by` shows: the one the main window selected, or the one a torn-off window
    /// lists.
    pub fn project(&self, by: Win) -> Option<&Project> {
        self.projects.get(self.active_project(by)?)
    }

    /// The place of the project `by` shows, if it shows one.
    pub fn active_project(&self, by: Win) -> Option<usize> {
        match by {
            Win::Main => self.active_project,
            Win::Torn(number) => self.project_index(self.torn_window(number)?.project.as_ref()?),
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

    /// Where the worktree `id` is, as `(project, branch)`.
    pub fn unit_of(&self, id: &WorktreeId) -> Option<(usize, usize)> {
        self.find_unit(|unit| unit.id == *id)
    }

    /// Where the checkout at `seat` is, as `(project, branch)`: what a terminal or a chat
    /// running in that folder on that host is attached to.
    pub fn unit_at(&self, seat: &Seat) -> Option<(usize, usize)> {
        self.find_unit(|unit| unit.is_at(seat))
    }

    fn find_unit(&self, found: impl Fn(&BranchUnit) -> bool) -> Option<(usize, usize)> {
        self.projects
            .iter()
            .enumerate()
            .find_map(|(project, held)| {
                let branch = (held.branches.iter()).position(&found)?;
                Some((project, branch))
            })
    }

    /// Where the project known by `key` is.
    pub fn project_index(&self, key: &Key) -> Option<usize> {
        self.projects.iter().position(|project| project.key == *key)
    }

    /// Where the project its host knows by its main checkout at `seat` is.
    pub fn project_at(&self, seat: &Seat) -> Option<usize> {
        let held = |project: &Project| project.part(&seat.host).is_some_and(|part| part.seat == *seat);
        self.projects.iter().position(held)
    }

    /// The main checkouts of the projects on this machine, in order, for the settings file.
    pub fn local_paths(&self) -> Vec<PathBuf> {
        (self.projects.iter())
            .filter_map(|project| project.here()?.local())
            .map(Path::to_path_buf)
            .collect()
    }

    /// Notes that the host of `seat` holds the project known by `key` there, called `name`:
    /// added unless it's there already. Where it is.
    pub fn hold_project(&mut self, key: &Key, name: SharedString, seat: Seat) -> usize {
        let Some(index) = self.project_index(key) else {
            self.projects.push(Project::new(key.clone(), name, seat));
            return self.projects.len() - 1;
        };
        let project = &mut self.projects[index];
        project.name = name;
        project.hold(seat);
        index
    }

    /// Adds a test's or a visual check's stand-in for a project a host lists at `seat`, unless
    /// it's there already, and the main window selects it.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn add_stand_in(&mut self, seat: Seat) -> usize {
        let name = seat.stand_in_project_name().into();
        let index = self.hold_project(&seat.stand_in_key(), name, seat);
        self.active_project = Some(index);
        index
    }

    /// Adds a test's stand-in for the project its host lists at `seat`, as `add_stand_in` does,
    /// with `worktrees` as the host lists them, each by the id a stand-in gives it. Where it is.
    #[cfg(test)]
    pub fn list_stand_in(&mut self, seat: Seat, worktrees: Vec<Worktree>) -> usize {
        let host = seat.host;
        let project = self.add_stand_in(seat);
        let named = (worktrees.into_iter())
            .map(|worktree| {
                let at = Seat {
                    host,
                    path: worktree.path.clone(),
                };
                Listed::unmoved(at.stand_in_id(), worktree)
            })
            .collect();
        self.set_worktrees((project, host), named, &[]);
        project
    }

    /// A test's workspace of stand-ins for the projects hosts list at `seats`, each its own,
    /// their worktrees not yet read, the first selected.
    #[cfg(test)]
    pub fn of_stand_ins(seats: impl IntoIterator<Item = Seat>) -> Self {
        let projects: Vec<Project> = seats.into_iter().map(Project::stand_in).collect();
        Workspace {
            active_project: (!projects.is_empty()).then_some(0),
            projects,
            ..Workspace::default()
        }
    }

    pub fn remove_project(&mut self, index: usize) {
        if index >= self.projects.len() {
            return;
        }
        let removed = self.projects.remove(index);
        let listing: Vec<u64> = (self.torn.iter())
            .filter(|torn| torn.project.as_ref() == Some(&removed.key))
            .map(|torn| torn.number)
            .collect();
        for number in listing {
            self.forget_window(number);
        }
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

    /// Lets go of what `host` held of the project at `project`: what the host held once it's
    /// heard without the project, the worktrees left in `order`. A project no other host holds
    /// goes.
    pub fn let_go(&mut self, project: usize, host: &HostId, order: &[WorktreeId]) {
        let held = (self.projects.get_mut(project)).is_none_or(|held| held.let_go(host, order));
        if !held {
            self.remove_project(project);
        }
    }

    /// Takes `worktrees` as what `host` lists now of `project`, the latest listing taken in:
    /// each worktree is on the host its current copy is on, with its tabs wherever it was, which
    /// is `host` for one the window had on another host unless that host's copy moved more; of
    /// those `host` had, the ones it no longer lists go; the other hosts' stay as they are.
    /// Every host's are in `order` by their ids, those it doesn't name after them, a host's after
    /// the hosts before it in git's order (`docs/sidebar.md` 5). The selected one stays selected;
    /// if it went away, a main checkout is selected (`Project::settle`).
    pub fn set_worktrees(
        &mut self,
        (project, host): (usize, HostId),
        worktrees: Vec<Listed>,
        order: &[WorktreeId],
    ) {
        self.taken += 1;
        let heard = Heard {
            taken: self.taken,
            worktrees,
        };
        let project = &mut self.projects[project];
        if let Some(part) = project.part_mut(&host) {
            part.heard = Some(heard);
            part.error = None;
        }
        project.settle(order);
    }

    /// Notes why `host`'s worktrees of `project` couldn't be read.
    pub fn set_error(&mut self, (project, host): (usize, HostId), error: impl Into<SharedString>) {
        let project = &mut self.projects[project];
        let error = error.into();
        let Some(part) = project.part_mut(&host) else {
            return;
        };
        if part.error.as_ref() != Some(&error) {
            log::warn!("couldn't read {}: {error}", part.seat.path.display());
        }
        part.error = Some(error);
    }

    /// `by` selects the worktree `id`, if a host listed it.
    pub fn select_worktree(&mut self, by: Win, id: &WorktreeId) -> bool {
        let Some((project, branch)) = self.unit_of(id) else {
            return false;
        };
        self.select_branch(by, project, branch);
        true
    }

    /// `by` selects the checkout at `seat`, if its host listed it: what a test or a visual
    /// check, which name no worktree by its id, select.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn select_at(&mut self, by: Win, seat: &Seat) -> bool {
        let Some((project, branch)) = self.unit_at(seat) else {
            return false;
        };
        self.select_branch(by, project, branch);
        true
    }

    /// `by` selects the checkout at `branch` of `project`, whose tab shows in place of a loose
    /// page, and in the main window of a pinned page or the Settings tab.
    pub fn select_branch(&mut self, by: Win, project: usize, branch: usize) {
        self.leave_apart_for(by);
        if by == Win::Main {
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

    /// Opens a tab of `kind` on the checkout `by` selected, if there is one: of any kind but a
    /// terminal, which comes with the terminal opened for it (`Pane::new`).
    pub fn new_tab(&mut self, by: Win, kind: NewPane) {
        if let Some(pane) = Pane::new(kind) {
            self.push_tab(by, Tab::Single(pane));
        }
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

    /// Window `by` leaves the loose page it showed for the checkout's tab, and the main window the
    /// Settings tab or the pinned page too: no other window lists them.
    pub(crate) fn leave_apart_for(&mut self, by: Win) {
        self.apart.leave(by);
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
