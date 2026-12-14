//! What the shell shows: the projects the user added, the checkouts git reports for each,
//! and the tabs open on each checkout: chats, terminals, pages, the checkout's Editor, files
//! shown as what they are, the agent desktop and devices.

use std::path::{Path, PathBuf};

use gpui_kit::SharedString;
use gpui_kit::assets::IconName;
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
mod terminals;
mod visits;
pub use branch::BranchUnit;
pub(crate) use chats::{chat_title, titles_at_work};
pub use closed::{Back, ClosedFrom, ClosedPane, ClosedTab};
#[cfg(test)]
pub use closed::KEPT;
pub use content::{ChatPane, CliChatPane, Content, Device, ViewerFile};
pub use front::Front;
pub use loose::Loose;
pub use page::{Browser, Unloaded};
pub use pane::Pane;
pub use pinned::Pinned;
pub use project::{Heard, Project};
pub use settings_tab::SettingsTab;
pub use tab::{Edge, SPLIT_MIN, Split, SplitAxis, Tab, Taken};
pub use visits::{Located, Spot, Visited};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneKind {
    Chat,
    Terminal,
    Browser,
    /// The checkout's Editor, VS Code's workbench (`crate::editor`): one at most on each
    /// checkout.
    Editor,
    /// A picture, a drawing or a PDF, shown as what it is (`crate::viewer`).
    Viewer,
    /// The agent desktop (`docs/agent-desktop.md` 9).
    Desktop,
    /// A device, or the picker until one is chosen (`docs/devices.md`): one tab per device.
    Device,
    /// A new tab not yet anything: the launcher, whose pick takes its place.
    Launcher,
}

impl PaneKind {
    /// The title a pane of this kind has until what it shows names it.
    pub(crate) fn new_tab_title(self) -> &'static str {
        match self {
            PaneKind::Chat => "New chat",
            PaneKind::Terminal => "zsh",
            PaneKind::Browser => "New tab",
            PaneKind::Editor => "Editor",
            PaneKind::Viewer => "File",
            PaneKind::Desktop => "Agent desktop",
            PaneKind::Device => "Devices",
            PaneKind::Launcher => "New Tab",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            PaneKind::Chat => IconName::MessageSquare,
            PaneKind::Terminal => IconName::SquareTerminal,
            PaneKind::Browser => IconName::Globe,
            PaneKind::Editor => IconName::SquareCode,
            PaneKind::Viewer => IconName::FileImage,
            PaneKind::Desktop => IconName::Bot,
            PaneKind::Device => IconName::Smartphone,
            PaneKind::Launcher => IconName::Plus,
        }
    }
}

/// The kinds of pane a tab opens empty as, from a menu, a key or the launcher (`Pane::new`).
/// The Editor isn't one: a checkout has one at most, which `Shell::edit` shows; nor is a
/// viewer, which always shows a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewPane {
    Chat,
    Terminal,
    Browser,
    Desktop,
    Device,
    Launcher,
}

impl NewPane {
    /// Every kind, as declared.
    #[cfg(test)]
    pub const ALL: [NewPane; 6] = [
        NewPane::Chat,
        NewPane::Terminal,
        NewPane::Browser,
        NewPane::Desktop,
        NewPane::Device,
        NewPane::Launcher,
    ];

    /// The kind of pane it opens.
    pub fn kind(self) -> PaneKind {
        match self {
            NewPane::Chat => PaneKind::Chat,
            NewPane::Terminal => PaneKind::Terminal,
            NewPane::Browser => PaneKind::Browser,
            NewPane::Desktop => PaneKind::Desktop,
            NewPane::Device => PaneKind::Device,
            NewPane::Launcher => PaneKind::Launcher,
        }
    }
}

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
    /// (`loose.rs`).
    apart: loose::Apart,
}

impl Workspace {
    pub fn project(&self) -> Option<&Project> {
        self.projects.get(self.active_project?)
    }

    /// The selected project's place, if one is shown.
    pub fn active_project(&self) -> Option<usize> {
        self.active_project
    }

    /// Selects the project at `index`; with `None`, or a place past the list, shows none.
    pub fn select_project(&mut self, index: Option<usize>) {
        self.active_project = index.filter(|&index| index < self.projects.len());
    }

    pub fn branch(&self) -> Option<&BranchUnit> {
        self.project()?.branch()
    }

    pub fn branch_mut(&mut self) -> Option<&mut BranchUnit> {
        let project = self.projects.get_mut(self.active_project?)?;
        project.branches.get_mut(project.active_branch)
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
    /// it's there already, and selects it.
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
        self.projects.remove(index);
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

    /// Selects the worktree `id`, if a host listed it.
    pub fn select_worktree(&mut self, id: &WorktreeId) -> bool {
        let Some((project, branch)) = self.unit_of(id) else {
            return false;
        };
        self.select_branch(project, branch);
        true
    }

    /// Selects the checkout at `seat`, if its host listed it: what a test or a visual check,
    /// which name no worktree by its id, select.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn select_at(&mut self, seat: &Seat) -> bool {
        let Some((project, branch)) = self.unit_at(seat) else {
            return false;
        };
        self.select_branch(project, branch);
        true
    }

    /// Selects the checkout at `branch` of `project`, whose tab shows in place of a pinned or
    /// a loose page.
    pub fn select_branch(&mut self, project: usize, branch: usize) {
        self.apart.leave();
        self.active_project = Some(project);
        self.projects[project].active_branch = branch;
    }

    pub fn select_tab(&mut self, project: usize, branch: usize, tab: usize) {
        self.select_branch(project, branch);
        if let Some(unit) = self.branch_mut() {
            unit.show(tab);
        }
    }

    /// Closes the tab at `tab` on `branch` of `project`, handing it back.
    pub fn close_tab(&mut self, project: usize, branch: usize, tab: usize) -> Option<Tab> {
        self.projects[project].branches[branch].close(tab)
    }

    /// Opens a tab of `kind` on the selected checkout, if there is one.
    pub fn new_tab(&mut self, kind: NewPane) {
        self.push_tab(Tab::Single(Pane::new(kind)));
    }

    /// Opens `tab` on the selected checkout, if there is one, and shows it.
    pub fn push_tab(&mut self, tab: Tab) {
        let Some(unit) = self.branch_mut() else {
            return;
        };
        unit.open(usize::MAX, tab);
        self.apart.leave();
    }

    /// Opens `tab` right after the tab shown on the selected checkout, or first when it has
    /// none, and shows it.
    pub fn open_beside_shown(&mut self, tab: Tab) {
        let Some(unit) = self.branch_mut() else {
            return;
        };
        unit.open(unit.shown().map_or(0, |shown| shown + 1), tab);
        self.apart.leave();
    }

    /// Opens `tab` right after the tab at `(project, branch, at)`, without showing it.
    pub fn insert_tab_after(&mut self, (project, branch, at): (usize, usize, usize), tab: Tab) {
        let Some(unit) = self.unit_mut(project, branch) else {
            return;
        };
        unit.insert(at + 1, tab);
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

    /// Where the selected checkout is, as `(project, branch)`, with or without a tab.
    pub fn selected_checkout(&self) -> Option<(usize, usize)> {
        let project = self.project()?;
        project.branch()?;
        Some((self.active_project?, project.active_branch))
    }

    /// Where the selected checkout's tab is, as `(project, branch, tab)`: the tab shown, unless
    /// a pinned or a loose page is (`pinned_shown`, `loose_shown`), or the Settings tab is over
    /// it. None while the selected checkout has no tab.
    pub fn shown_tab(&self) -> Option<(usize, usize, usize)> {
        let (project, branch) = self.selected_checkout()?;
        Some((project, branch, self.branch()?.shown()?))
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
