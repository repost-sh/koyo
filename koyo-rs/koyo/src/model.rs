//! What the shell shows: the projects the user added, the checkouts git reports for each,
//! and the tabs open on each checkout: chats, terminals, pages, the checkout's Editor, files
//! shown as what they are, the agent desktop and devices.

use std::path::{Path, PathBuf};

use gpui_kit::SharedString;
use gpui_kit::assets::IconName;
use koyo_git::Worktree;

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
mod settings_tab;
mod shape;
mod tab;
mod terminals;
mod visits;
pub use branch::BranchUnit;
pub(crate) use chats::{chat_title, titles_at_work};
pub use closed::{ClosedFrom, ClosedTab};
pub use content::{ChatPane, CliChatPane, Content, Device, ViewerFile};
pub use front::Front;
pub use loose::Loose;
pub use page::{Browser, Unloaded};
pub use pane::Pane;
pub use pinned::Pinned;
pub use settings_tab::SettingsTab;
pub use tab::{Edge, SPLIT_MIN, Split, SplitAxis, Tab};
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

/// A git repository the user added, by its main checkout.
#[derive(Clone, Debug)]
pub struct Project {
    pub path: PathBuf,
    pub name: SharedString,
    /// Empty until git has been asked for them.
    pub branches: Vec<BranchUnit>,
    pub active_branch: usize,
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
            active_branch: 0,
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

    pub fn branch(&self) -> Option<&BranchUnit> {
        self.branches.get(self.active_branch)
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
    /// (`loose.rs`).
    apart: loose::Apart,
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
        }
    }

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

    /// Adds the project at `path` unless it is already there, and selects it.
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
        let selected = project.branch().map(|unit| unit.worktree.path.clone());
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

    /// Selects the checkout at `path` in `project`, if git reported it.
    pub fn select_worktree(&mut self, project: usize, path: &Path) -> bool {
        let Some(branch) = self.projects[project]
            .branches
            .iter()
            .position(|unit| unit.worktree.path == path)
        else {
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
