//! What a selector picks (`docs/app-control.md` 3): a project by the path it's listed by, its
//! main checkout's on the host that acts for it (`info::project_path`), or its name when no
//! other project has it; a worktree by its checkout's path, its branch when that's unique, or
//! `current`, the caller's; left out, the caller's worktree, else the one selected in the
//! window; and a pane by its id, a worktree's. A worktree's path names a folder on this
//! machine, where the caller is.

use std::path::{Path, PathBuf};

use koyo_app_control::{ControlError, ErrorCode};

use crate::blocking::Blocking;
use koyo_git::Head;

use super::super::Caller;
use super::info;
use super::sight::{
    no_pane, outside, sees_at, sees_tab, sees_unit, seat_project, seat_worktree, window_index,
};
use super::targets::{ClosedAt, PaneAt, ProjectAt, TerminalAt, WorktreeAt};
use super::Seen;
use crate::model::{BranchUnit, ClosedFrom, Spot, Workspace};
use crate::place::HostId;
use koyo_term_control::Handle;

/// Where a tab is, as `(project, branch, tab)`.
pub(crate) type TabAt = (usize, usize, usize);

/// Which of `paths` names the folder `path` does, an absolute path: as written, else with
/// links followed, each folder looked up only when the plain comparison found none.
fn find_folder<'a>(
    mut paths: impl Iterator<Item = &'a Path> + Clone,
    path: &Path,
) -> Option<usize> {
    if !path.is_absolute() {
        return None;
    }
    paths.clone().position(|known| known == path).or_else(|| {
        let path = canonical(path);
        paths.position(|known| canonical(known) == path)
    })
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The project `selector` names.
pub(crate) fn project(workspace: &Workspace, selector: &str) -> Result<usize, ControlError> {
    let projects = &workspace.projects;
    let listed = projects.iter().map(|project| project.first_part().seat.path.as_path());
    if let Some(found) = find_folder(listed, Path::new(selector)) {
        return Ok(found);
    }
    let named: Vec<usize> = (0..projects.len())
        .filter(|&at| projects[at].name.as_ref() == selector)
        .collect();
    match named.as_slice() {
        [at] => Ok(*at),
        [] => Err(ControlError::not_found(format!(
            "No project is called “{selector}” or has its main checkout there; project_list lists them."
        ))
        .with_details(serde_json::json!({ "candidates": paths(workspace) }))),
        many => Err(ControlError::ambiguous(
            format!("More than one project is called “{selector}”; name it by its path."),
            &(many.iter())
                .map(|&at| info::project_path(&projects[at]))
                .collect::<Vec<_>>(),
        )),
    }
}

fn paths(workspace: &Workspace) -> Vec<String> {
    workspace.projects.iter().map(info::project_path).collect()
}

/// The worktree `selector` names, among `project`'s when that's given, as `(project, branch)`.
/// Left out, the caller's worktree, else the selected one.
pub(crate) fn worktree(
    caller: &Caller,
    workspace: &Workspace,
    selector: Option<&str>,
    project: Option<&str>,
) -> Result<(usize, usize), ControlError> {
    let within = project
        .map(|project| self::project(workspace, project))
        .transpose()?;
    let in_scope = |at: usize| within.is_none_or(|within| within == at);
    let units: Vec<(usize, usize, &BranchUnit)> = (workspace.projects.iter().enumerate())
        .filter(|(at, _)| in_scope(*at))
        .flat_map(|(at, project)| {
            (project.branches.iter().enumerate()).map(move |(branch, unit)| (at, branch, unit))
        })
        .collect();
    let found = match selector {
        None => caller_worktree(caller, workspace)
            .filter(|(at, _)| in_scope(*at))
            .or_else(|| selected(workspace, within))
            .ok_or_else(|| ControlError::not_found("No worktree is selected in the window.")),
        Some("current") => caller_worktree(caller, workspace).ok_or_else(|| {
            ControlError::not_found(
                "This caller runs in no checkout of a project in Koyo, so it has no current worktree.",
            )
        }),
        Some(selector) => by_selector(&units, selector),
    };
    found.map_err(|error| still_reading(workspace, error))
}

/// The worktree `selector` names among `units`: by its checkout's path; else by the branch
/// it has checked out; else by the name it was made with, as its folder is named after it.
fn by_selector(
    units: &[(usize, usize, &BranchUnit)],
    selector: &str,
) -> Result<(usize, usize), ControlError> {
    let local: Vec<(usize, usize, &Path)> = (units.iter())
        .filter_map(|(project, branch, unit)| Some((*project, *branch, unit.local()?)))
        .collect();
    let paths = local.iter().map(|(_, _, path)| *path);
    if let Some(at) = find_folder(paths, Path::new(selector)) {
        let (project, branch, _) = local[at];
        return Ok((project, branch));
    }
    let by_branch = |unit: &BranchUnit| matches!(&unit.worktree.head, Head::Branch(branch) if branch == selector);
    let slug = koyo_git::slugify(selector);
    let by_name = |unit: &BranchUnit| {
        unit.worktree
            .path
            .file_name()
            .is_some_and(|folder| *folder == *slug)
    };
    let mut named: Vec<&(usize, usize, &BranchUnit)> = units
        .iter()
        .filter(|(_, _, unit)| by_branch(unit))
        .collect();
    if named.is_empty() && !slug.is_empty() {
        named = units.iter().filter(|(_, _, unit)| by_name(unit)).collect();
    }
    match named.as_slice() {
        [(at, branch, _)] => Ok((*at, *branch)),
        [] => Err(ControlError::not_found(format!(
            "No worktree is at “{selector}”, has that branch checked out or was made with that name; project_list lists them."
        ))),
        many => Err(ControlError::ambiguous(
            format!(
                "More than one worktree has “{selector}” checked out; name it by its path or pass its project."
            ),
            &(many.iter())
                .map(|(_, _, unit)| unit.worktree.path.display().to_string())
                .collect::<Vec<_>>(),
        )),
    }
}

/// A worktree not found, said as a moment's wait mending it while git hasn't yet reported
/// a project's worktrees, as just after launch: every repository has its main checkout.
fn still_reading(workspace: &Workspace, error: ControlError) -> ControlError {
    let reading = (workspace.projects.iter())
        .any(|project| project.branches.is_empty() && project.error().is_none());
    if reading && error.code == ErrorCode::NotFound {
        return ControlError::not_found(
            "Koyo is still reading its projects' worktrees; try again in a moment.",
        )
        .retryable(true);
    }
    error
}

/// The worktree the caller runs in, as its environment or its working folder say.
fn caller_worktree(caller: &Caller, workspace: &Workspace) -> Option<(usize, usize)> {
    (caller.worktree.iter().chain(caller.cwd.iter())).find_map(|path| containing(workspace, path))
}

/// The checkout holding `path`, the deepest when one is inside another.
/// Compared as written first, then with links followed, so most calls look up no folder.
pub(crate) fn containing(workspace: &Workspace, path: &Path) -> Option<(usize, usize)> {
    let units: Vec<(usize, usize, &Path)> = (workspace.projects.iter().enumerate())
        .flat_map(|(at, project)| {
            (project.branches.iter().enumerate())
                .filter_map(move |(branch, unit)| Some((at, branch, unit.local()?)))
        })
        .collect();
    let checkouts: Vec<&Path> = units.iter().map(|(_, _, checkout)| *checkout).collect();
    let found = deepest(&checkouts, path, canonical)?;
    units.get(found).map(|(at, branch, _)| (*at, *branch))
}

/// As [`containing`], which of `checkouts` holds `path`, off the main thread.
pub(crate) fn holding(checkouts: &[PathBuf], path: &Path, _: Blocking<'_>) -> Option<usize> {
    let followed = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let checkouts: Vec<&Path> = checkouts.iter().map(PathBuf::as_path).collect();
    deepest(&checkouts, path, followed)
}

/// Which of `checkouts` holds `path`, the deepest: compared as written, then with links
/// followed by `followed`.
fn deepest(checkouts: &[&Path], path: &Path, followed: impl Fn(&Path) -> PathBuf) -> Option<usize> {
    let deepest = |inside: &dyn Fn(&Path) -> bool| {
        (checkouts.iter().enumerate())
            .filter(|(_, checkout)| inside(checkout))
            .max_by_key(|(_, checkout)| checkout.components().count())
            .map(|(at, _)| at)
    };
    deepest(&|checkout| path.starts_with(checkout)).or_else(|| {
        let path = followed(path);
        deepest(&|checkout| path.starts_with(followed(checkout)))
    })
}

/// The selected worktree, of project `within` when that's given.
fn selected(workspace: &Workspace, within: Option<usize>) -> Option<(usize, usize)> {
    let at = within.or(workspace.active_project())?;
    let project = workspace.projects.get(at)?;
    project.branches.get(project.active_branch)?;
    Some((at, project.active_branch))
}

/// The tab holding pane `id`, and so the pane's checkout: a worktree's only. A pinned or a
/// loose page is the person's, which no window tool shows, moves or closes, and is refused so.
pub(crate) fn pane(workspace: &Workspace, id: u64) -> Result<TabAt, ControlError> {
    if let Some((at, _)) = workspace.find_pane(|pane| pane.id == id) {
        return Ok(at);
    }
    let persons = |kind: &str| {
        ControlError::not_found(format!(
            "Pane {id} is the person's {kind} page: showing, moving, splitting and closing it is theirs, so the window tools leave it be. The browser tools reach it with their consent, which browser_claim asks for."
        ))
    };
    Err(match workspace.spot_of(id) {
        Some(Spot::Pinned) => persons("pinned"),
        Some(Spot::Loose(_)) => persons("loose"),
        Some(Spot::Checkout(..)) | None => {
            ControlError::not_found(format!("No pane {id} is open; tab_list lists the panes."))
        }
    })
}

impl Seen<'_> {
    /// The project `selector` names; left out, the one the caller's worktree is of, else the
    /// selected one. Acted on through its part on the host that acts for it.
    pub fn project(&self, selector: Option<&str>) -> Result<ProjectAt, ControlError> {
        let caller = self.caller;
        self.read(|shell, _| {
            let workspace = &shell.workspace;
            if let Some(held) = caller.sight.held() {
                return seat_project(workspace, held, selector);
            }
            let at = match selector {
                Some(selector) => project(workspace, selector)?,
                None => worktree(caller, workspace, None, None)?.0,
            };
            let project = &workspace.projects[at];
            Ok(ProjectAt::of(project, project.first_part().seat.host))
        })
    }

    /// The worktree `selector` names, among `project`'s when that's given; left out, the
    /// caller's, else the selected one.
    pub fn worktree(
        &self,
        selector: Option<&str>,
        project: Option<&str>,
    ) -> Result<WorktreeAt, ControlError> {
        let caller = self.caller;
        self.read(|shell, _| {
            let workspace = &shell.workspace;
            if let Some(held) = caller.sight.held() {
                return seat_worktree(workspace, held, selector, project);
            }
            let (project, branch) = worktree(caller, workspace, selector, project)?;
            Ok(WorktreeAt::at(workspace.projects[project].branches[branch].seat()))
        })
    }
}

impl Seen<'_> {
    /// Pane `id`, of a worktree's tab: a pinned or a loose page is the person's, and refused so;
    /// one out of the caller's sight isn't there.
    pub fn pane(&self, id: u64) -> Result<PaneAt, ControlError> {
        let sight = self.sight();
        self.read(|shell, _| {
            let workspace = &shell.workspace;
            if sight.held().is_none() {
                return pane(workspace, id).map(|_| PaneAt::of(id));
            }
            (workspace.find_pane(|pane| pane.id == id))
                .filter(|(at, _)| sees_at(workspace, sight, *at))
                .map(|_| PaneAt::of(id))
                .ok_or_else(|| no_pane(id))
        })
    }

    /// The worktree whose tab holds `pane`.
    pub fn pane_worktree(&self, pane: PaneAt) -> Result<WorktreeAt, ControlError> {
        let sight = self.sight();
        self.read(|shell, _| {
            let (project, branch, _) = pane.find(&shell.workspace, sight)?;
            Ok(WorktreeAt::at(shell.workspace.projects[project].branches[branch].seat()))
        })
    }

    /// The first pane of `worktree`'s tab at `index`, a tab in the caller's sight.
    pub fn tab_at(&self, worktree: &WorktreeAt, index: u32) -> Result<PaneAt, ControlError> {
        let sight = self.sight();
        self.read(|shell, _| {
            let (project, branch) = worktree.find(&shell.workspace, sight)?;
            let unit = &shell.workspace.projects[project].branches[branch];
            let seen = usize::try_from(index).unwrap_or(usize::MAX);
            let found = window_index(sight, unit, seen).and_then(|tab| unit.tabs().get(tab));
            found.map(|tab| PaneAt::of(tab.first().id)).ok_or_else(|| match sight.held() {
                None => ControlError::not_found(format!(
                    "That worktree has {} tabs, so none at index {index}.",
                    unit.tabs().len()
                )),
                Some(_) => ControlError::not_found(format!(
                    "No tab is at index {index}; tab_list lists the tabs."
                )),
            })
        })
    }

    /// The terminal `handle`, shown in a tab or not: one this machine runs, for a caller of this
    /// Mac; one of its worktree on its host, in a tab in its sight or none, for a seat.
    pub fn terminal(&self, handle: &str) -> Result<TerminalAt, ControlError> {
        let handle = Handle(handle.to_owned());
        let sight = self.sight();
        self.read(|shell, _| {
            let Some(held) = sight.held() else {
                let host = HostId::This;
                let known = shell.terminal_tab(host, &handle).is_some()
                    || shell.terminal_named(host, &handle).is_some();
                return known.then(|| TerminalAt::of(host, handle.clone())).ok_or_else(|| no_terminal(&handle));
            };
            let host = held.seat.host;
            let in_tab = shell.terminal_tab(host, &handle);
            let in_seat = match in_tab {
                Some(at) => sees_at(&shell.workspace, sight, at),
                None => shell.terminal_named(host, &handle).is_some_and(|(_, worktree)| worktree == Some(held.seat.path.as_path())),
            };
            in_seat
                .then(|| TerminalAt::of(host, handle.clone()))
                .ok_or_else(|| outside(format!("terminal {}", handle.0)))
        })
    }

    /// The worktree's tab closed last, of a worktree still listed, in the caller's sight.
    pub fn closed(&self) -> Result<ClosedAt, ControlError> {
        let sight = self.sight();
        self.read(|shell, _| {
            let workspace = &shell.workspace;
            let listed = |worktree| {
                (workspace.unit_of(worktree))
                    .is_some_and(|(project, branch)| sees_unit(sight, &workspace.projects[project].branches[branch]))
            };
            (workspace.closed_tabs().iter().rev())
                .find_map(|closed| match &closed.from {
                    ClosedFrom::Checkout(worktree) if listed(worktree) && sees_tab(sight, &closed.tab) => {
                        Some(ClosedAt::of(worktree.clone(), closed.tab.first().id))
                    }
                    _ => None,
                })
                .ok_or_else(|| ControlError::not_found("No closed tab is left to reopen."))
        })
    }
}

/// No terminal Koyo runs is `handle`.
pub(super) fn no_terminal(handle: &Handle) -> ControlError {
    ControlError::new(
        ErrorCode::TerminalNotFound,
        format!("Koyo runs no terminal {handle}; terminal_list lists them.", handle = handle.0),
    )
}
