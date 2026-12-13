//! What a caller sees of the window (design 5.1): all of it, for a caller of this Mac; for a held
//! seat, its worktree on its host, compared exactly as the host named it, and of its tabs those
//! whose every pane is of a kind it's served, so a page, an editor, the Changes, the agent desktop
//! or a device in its worktree is out of its sight, and so is the tab holding it. Every resolver,
//! list and act of `seen/` asks here, so nothing out of sight is named, listed or acted on.

use std::path::Path;

use koyo_app_control::{ControlError, ErrorCode};

use super::info;
use super::targets::{ProjectAt, WorktreeAt};
use crate::control::caller::{Held, Sight};
use crate::model::{BranchUnit, Project, Tab, Workspace};

/// Whether `unit` is in `sight`.
pub(super) fn sees_unit(sight: &Sight, unit: &BranchUnit) -> bool {
    sight.held().is_none_or(|held| unit.seat() == held.seat)
}

/// Whether `tab` is in `sight`: every pane of it of a kind `sight` is served.
pub(super) fn sees_tab(sight: &Sight, tab: &Tab) -> bool {
    (tab.panes().into_iter()).all(|pane| sight.serves(info::kind(&pane.content).reach()))
}

/// Where the window's tab `tab` of `unit` is among the tabs `sight` sees of it: the tabs before
/// it that are in its sight. A caller numbers a worktree's tabs among those it sees, in what it
/// reads and what it names (design 5.4, row 17), so a seat counts no tab out of its sight, and a
/// caller of this Mac counts them all.
pub(super) fn seen_index(sight: &Sight, unit: &BranchUnit, tab: usize) -> usize {
    let before = unit.tabs().get(..tab).unwrap_or(unit.tabs());
    before.iter().filter(|tab| sees_tab(sight, tab)).count()
}

/// The window's place of the tab `index` among those of `unit` `sight` sees, if there's one.
pub(super) fn window_index(sight: &Sight, unit: &BranchUnit, index: usize) -> Option<usize> {
    (unit.tabs().iter().enumerate())
        .filter(|(_, tab)| sees_tab(sight, tab))
        .nth(index)
        .map(|(at, _)| at)
}

/// Where in the window the tab at `from` of `unit` goes to be at `to` among the tabs `sight` sees,
/// its own place taken out first, as the window's move takes it: in front of the tab it then comes
/// before, else just after the last it sees, past the end being last.
pub(super) fn moved_to(sight: &Sight, unit: &BranchUnit, from: usize, to: usize) -> usize {
    let others: Vec<usize> = (unit.tabs().iter().enumerate())
        .filter(|(at, tab)| *at != from && sees_tab(sight, tab))
        .map(|(at, _)| at)
        .collect();
    let taken_out = |at: usize| if at > from { at - 1 } else { at };
    match others.get(to) {
        Some(&before) => taken_out(before),
        None => others.last().map_or(from, |&last| taken_out(last) + 1),
    }
}

/// Whether the tab at `(project, branch, tab)` of `workspace` is in `sight`.
pub(super) fn sees_at(workspace: &Workspace, sight: &Sight, (project, branch, tab): (usize, usize, usize)) -> bool {
    let unit = (workspace.projects.get(project)).and_then(|held| held.branches.get(branch));
    unit.is_some_and(|unit| {
        sees_unit(sight, unit) && unit.tabs().get(tab).is_some_and(|tab| sees_tab(sight, tab))
    })
}

/// The path `project` is named by to `sight`: its part's on the seat's host for a seat, else as
/// every caller of this Mac names it (`info::project_path`).
pub(super) fn project_path(project: &Project, sight: &Sight) -> String {
    match sight.held() {
        None => info::project_path(project),
        Some(held) => (project.part(&held.seat.host))
            .map_or_else(|| info::project_path(project), |part| part.seat.path.display().to_string()),
    }
}

/// What a seat is refused for naming `what`, which isn't in its worktree.
pub(super) fn outside(what: impl std::fmt::Display) -> ControlError {
    ControlError::new(
        ErrorCode::ScopeDenied,
        format!("A chat on a server acts in its own worktree: {what} isn't in it."),
    )
}

/// A pane out of a caller's sight, answered as one that isn't open.
pub(super) fn no_pane(id: u64) -> ControlError {
    ControlError::not_found(format!("No pane {id} is open; tab_list lists the panes."))
}

/// The seat's worktree, as `(project, branch)`, while the window lists it.
pub(super) fn seat_unit(workspace: &Workspace, held: &Held) -> Result<(usize, usize), ControlError> {
    (workspace.unit_at(&held.seat))
        .ok_or_else(|| ControlError::not_found("Koyo's window doesn't show this chat's worktree."))
}

/// The project of the seat's worktree, acted on through its part on the seat's host, which
/// `selector` must name when it's given: by the path the seat lists it by, or its name.
pub(super) fn seat_project(
    workspace: &Workspace,
    held: &Held,
    selector: Option<&str>,
) -> Result<ProjectAt, ControlError> {
    let (at, _) = seat_unit(workspace, held)?;
    let project = &workspace.projects[at];
    let sight = Sight::Seat(held.clone());
    if let Some(selector) = selector
        && project_path(project, &sight) != selector
        && project.name.as_ref() != selector
    {
        return Err(outside(format!("the project “{selector}”")));
    }
    Ok(ProjectAt::of(project, held.seat.host))
}

/// The seat's worktree, which `selector` must name when it's given and isn't `current`: by its
/// folder as the host named it, the branch it has checked out, or the name it was made with;
/// within `project`, which must be its own.
pub(super) fn seat_worktree(
    workspace: &Workspace,
    held: &Held,
    selector: Option<&str>,
    project: Option<&str>,
) -> Result<WorktreeAt, ControlError> {
    if project.is_some() {
        seat_project(workspace, held, project)?;
    }
    let (at, branch) = seat_unit(workspace, held)?;
    let unit = &workspace.projects[at].branches[branch];
    let names = |selector: &str| {
        let slug = koyo_git::slugify(selector);
        let folder = unit.worktree.path.file_name();
        Path::new(selector) == held.seat.path
            || unit.worktree.head.branch() == Some(selector)
            || (!slug.is_empty() && folder.is_some_and(|folder| *folder == *slug))
    };
    match selector {
        None | Some("current") => Ok(WorktreeAt::at(held.seat.clone())),
        Some(selector) if names(selector) => Ok(WorktreeAt::at(held.seat.clone())),
        Some(selector) => Err(outside(format!("the worktree “{selector}”"))),
    }
}
