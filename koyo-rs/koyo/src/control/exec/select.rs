//! What a selector picks (`docs/app-control.md` 3): a project by the path it's listed by, its
//! main checkout's on the host that acts for it (`info::project_path`), or its name when no
//! other project has it; a worktree by its checkout's path, its id, which it keeps on whatever
//! host it's on, its branch when that's unique, or `current`, the caller's; left out, the caller's worktree, else the one selected in the
//! window; and a pane by its id, a worktree's. A worktree's path names a folder on the caller's
//! host first, as the caller's own worktree does.

use std::path::{Path, PathBuf};

use koyo_app_api::{ControlError, Details, ErrorCode};

use crate::blocking::Blocking;
use koyo_git::Head;

use super::super::Caller;
use super::info;
use crate::model::Win;
use crate::model::{BranchUnit, Spot, Workspace};
use crate::place::HostId;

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
        .with_details(Details::Candidates {
            candidates: paths(workspace),
        })),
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
        Some(selector) => by_selector(&units, selector, caller.host),
    };
    found.map_err(|error| still_reading(workspace, error))
}

/// The worktree `selector` names among `units`, for a caller on `host`: by its checkout's path;
/// else by its id, as a device of the pool names a worktree on any host; else by the branch it
/// has checked out; else by the name it was made with, as its folder is named after it.
fn by_selector(
    units: &[(usize, usize, &BranchUnit)],
    selector: &str,
    host: HostId,
) -> Result<(usize, usize), ControlError> {
    if let Some(found) = at_path(units, Path::new(selector), host) {
        return Ok(found);
    }
    if let Some((at, branch, _)) = units.iter().find(|(_, _, unit)| unit.id.0 == selector) {
        return Ok((*at, *branch));
    }
    let by_branch = |unit: &BranchUnit| matches!(&unit.worktree.head, Head::Branch(branch) if branch == selector);
    let slug = koyo_worktree_names::slugify(selector);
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

/// The worktree of `units` whose checkout is at `path`: as written, `host`'s first, as a caller
/// there names its own; else this machine's with links followed.
fn at_path(
    units: &[(usize, usize, &BranchUnit)],
    path: &Path,
    host: HostId,
) -> Option<(usize, usize)> {
    let written = |on_host: bool| {
        (units.iter())
            .find(|(_, _, unit)| (unit.host == host) == on_host && unit.worktree.path == path)
            .map(|(project, branch, _)| (*project, *branch))
    };
    if let Some(found) = written(true).or_else(|| written(false)) {
        return Some(found);
    }
    let local: Vec<(usize, usize, &Path)> = (units.iter())
        .filter_map(|(project, branch, unit)| Some((*project, *branch, unit.local()?)))
        .collect();
    let at = find_folder(local.iter().map(|(_, _, path)| *path), path)?;
    Some((local[at].0, local[at].1))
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

/// The worktree the caller runs in, as its environment or its working folder say, on its host.
fn caller_worktree(caller: &Caller, workspace: &Workspace) -> Option<(usize, usize)> {
    (caller.worktree.iter().chain(caller.cwd.iter()))
        .find_map(|path| containing(workspace, caller.host, path))
}

/// The checkout of `host` holding `path`, the deepest when one is inside another.
/// Compared as written first, then, on this machine, with links followed, so most calls look up
/// no folder.
pub(crate) fn containing(workspace: &Workspace, host: HostId, path: &Path) -> Option<(usize, usize)> {
    let units: Vec<(usize, usize, &Path)> = (workspace.projects.iter().enumerate())
        .flat_map(|(at, project)| {
            (project.branches.iter().enumerate())
                .filter(|(_, unit)| unit.host == host)
                .map(move |(branch, unit)| (at, branch, unit.worktree.path.as_path()))
        })
        .collect();
    let checkouts: Vec<&Path> = units.iter().map(|(_, _, checkout)| *checkout).collect();
    let followed = |path: &Path| {
        if host.is_this() {
            canonical(path)
        } else {
            path.to_path_buf()
        }
    };
    let found = deepest(&checkouts, path, followed)?;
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
    let at = within.or(workspace.active_project(Win::Main))?;
    let project = workspace.projects.get(at)?;
    project.branches.get(project.active_branch(Win::Main))?;
    Some((at, project.active_branch(Win::Main)))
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
        Some(Spot::Loose(..)) => persons("loose"),
        Some(Spot::Checkout(..)) | None => {
            ControlError::not_found(format!("No pane {id} is open; tab_list lists the panes."))
        }
    })
}
