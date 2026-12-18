//! Worktrees: the branches a new one can start from, making one as the New Worktree dialog
//! does, selecting one, and deleting one as the Delete Worktree dialog does, refusing what
//! would lose work unless forced. Each goes through the host that holds the project or the
//! worktree, off the UI thread.

use std::path::PathBuf;

use gpui_kit::{App, AsyncApp, Task, WeakEntity};
use koyo_app_api::{ControlError, Details};
use koyo_app_api::ops::shared::count;
use koyo_app_api::ops::worktree::{
    Branch, NewWorktree, WorktreeBranchesOutput, WorktreeCreateInput, WorktreeCreateOutput,
    WorktreeDeleteInput, WorktreeDeleteOutput, WorktreeSelectInput, WorktreeSelectOutput,
};
use koyo_git::Ref;
use koyo_workspace_control::{Head, Inspected, Loss};

use super::super::confirm::Question;
use super::super::{Caller, policy};
use super::{
    Exec, info, main_shell, select, try_update_shell, update_shell, window_closed,
};
use crate::place::{Seat, WorktreeId};
use crate::shell::Shell;
use crate::{delete_worktree, new_worktree};

/// A project, as its host's work on it needs it.
struct Project {
    shell: WeakEntity<Shell>,
    /// Its main checkout on the caller's host when the project has one there, else on the host
    /// that acts for it, as the window picks it (`model::Project::first_part`), where that host
    /// works on it.
    seat: Seat,
    /// The branch its main checkout there has checked out, as the window lists it.
    current: Option<String>,
}

/// The project `selector` names; left out, the caller's, else the selected one.
fn project(caller: &Caller, selector: Option<&str>, cx: &App) -> Result<Project, ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let workspace = &shell.read(cx).shared.read(cx).workspace;
    let at = match selector {
        Some(selector) => select::project(workspace, selector)?,
        None => select::worktree(caller, workspace, None, None)?.0,
    };
    let project = &workspace.projects[at];
    let part = project.part(&caller.host).unwrap_or_else(|| project.first_part());
    let seat = part.seat.clone();
    let current = (project.branches.iter())
        .find(|unit| unit.is_main() && unit.host == seat.host)
        .and_then(|unit| unit.worktree.head.branch())
        .map(str::to_owned);
    Ok(Project {
        shell: shell.downgrade(),
        seat,
        current,
    })
}

/// The branches a new worktree of the project can start from, and how it'd be named.
pub(crate) fn branches(
    caller: &Caller,
    selector: Option<&str>,
    cx: &mut App,
) -> Result<Exec<WorktreeBranchesOutput>, ControlError> {
    let project = project(caller, selector, cx)?;
    let reading = new_worktree::read_branches(project.seat.clone(), cx);
    let current = project.current;
    Ok(Exec::Later(cx.spawn(async move |_: &mut AsyncApp| {
        let branches = reading.await.map_err(ControlError::git_failed)?;
        let mut listed: Vec<Branch> = (branches.branches.iter())
            .map(|branch| Branch {
                name: branch.to_string(),
                remote: matches!(branch, Ref::Remote { .. }),
                current: matches!(branch, Ref::Local(name) if Some(name) == current.as_ref()),
            })
            .collect();
        listed.sort_by_key(|branch| branch.remote);
        Ok(WorktreeBranchesOutput {
            branches: listed,
            default_base: branches
                .default
                .map(|base| base.to_string())
                .unwrap_or_default(),
            prefix: branches.prefix.unwrap_or_default(),
            worktrees_dir: branches.folder.display().to_string(),
        })
    })))
}

/// Makes a worktree as the New Worktree dialog does, and lists it: selected with a chat open on
/// it when `select` says, or as the person set what agents open to show.
pub(crate) fn create(
    caller: &Caller,
    input: WorktreeCreateInput,
    cx: &mut App,
) -> Result<Exec<WorktreeCreateOutput>, ControlError> {
    let project = project(caller, input.project.as_deref(), cx)?;
    let existing = input.existing.unwrap_or(false);
    if existing && input.base.is_none() {
        return Err(ControlError::invalid_input(
            "Name the branch to work on as `base` when `existing` is true.",
        ));
    }
    let select = policy::shows(input.select, cx);
    let reading = new_worktree::read_branches(project.seat.clone(), cx);
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        let branches = reading.await.map_err(ControlError::git_failed)?;
        let base = match &input.base {
            Some(base) => (branches.branches.iter())
                .find(|branch| branch.to_string() == *base)
                .cloned()
                .ok_or_else(|| {
                    ControlError::not_found(format!(
                        "The project has no branch {base}; worktree_branches lists them."
                    ))
                })?,
            None => branches.default.clone().ok_or_else(|| {
                ControlError::invalid_input("The project has no branch to start from; pass `base`.")
            })?,
        };
        let request =
            new_worktree::request(input.name, base, existing, branches.prefix, branches.folder);
        let Project { shell, seat, .. } = project;
        let creating = cx.update(|cx| new_worktree::create(shell, seat, request, select, cx));
        let worktree = creating.await.map_err(ControlError::git_failed)?;
        let branch = match worktree.head {
            koyo_git::Head::Branch(branch) | koyo_git::Head::Detached(branch) => branch,
        };
        Ok(WorktreeCreateOutput {
            worktree: NewWorktree {
                path: worktree.path.display().to_string(),
                branch,
            },
        })
    })))
}

/// Selects the worktree `input` names.
pub(crate) fn select(
    caller: &Caller,
    input: &WorktreeSelectInput,
    cx: &mut App,
) -> Result<WorktreeSelectOutput, ControlError> {
    let selected = try_update_shell(cx, |shell, window, cx| {
        let by = shell.win;
        let (project, branch) = shell.shared.update(cx, |shared, cx| {
            let (project, branch) = select::worktree(
                caller,
                &shared.workspace,
                Some(&input.worktree),
                input.project.as_deref(),
            )?;
            shared.workspace.select_branch(by, project, branch);
            cx.notify();
            Ok::<_, ControlError>((project, branch))
        })?;
        shell.follow_selection(window, cx);
        cx.notify();
        let worktree = info::worktree_at(shell, (project, branch), cx)
            .ok_or_else(|| ControlError::not_found("The worktree went away."))?;
        Ok(WorktreeSelectOutput {
            project: info::project_path(&shell.shared.read(cx).workspace.projects[project]),
            worktree,
        })
    })?;
    Ok(selected)
}

/// The worktree to delete: its project's main checkout on its host, the worktree, its checkout,
/// and what it's called.
struct Doomed {
    project: Seat,
    id: WorktreeId,
    path: PathBuf,
    name: String,
}

fn doomed(caller: &Caller, input: &WorktreeDeleteInput, cx: &App) -> Result<Doomed, ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let shell = shell.read(cx);
    let (project, branch) = select::worktree(
        caller,
        &shell.shared.read(cx).workspace,
        Some(&input.worktree),
        None,
    )?;
    let project = &shell.shared.read(cx).workspace.projects[project];
    let unit = &project.branches[branch];
    if unit.is_main() {
        return Err(ControlError::invalid_input(
            "That's the project's main checkout, which git can't delete; project_remove takes the project out of the sidebar.",
        ));
    }
    let project = (project.part(&unit.host))
        .map(|part| part.seat.clone())
        .ok_or_else(|| ControlError::not_found("No host holds that worktree's project."))?;
    Ok(Doomed {
        project,
        id: unit.id.clone(),
        name: unit.name().to_string(),
        path: unit.worktree.path.clone(),
    })
}

/// Refuses a deletion that would lose work, unless `force`.
fn refuse_loss(loss: &Loss, force: bool) -> Result<(), ControlError> {
    if force || (loss.changes.is_empty() && loss.unmerged == 0) {
        return Ok(());
    }
    Err(ControlError::invalid_input(format!(
        "Deleting it would lose {}; pass `force: true` to delete them with it.",
        losses(loss, 0)
    ))
    .with_details(Details::Loss {
        changes: loss.changes.clone(),
        unmerged: u32::try_from(loss.unmerged).unwrap_or(u32::MAX),
    }))
}

/// What deleting loses, as the question names it.
fn losses(loss: &Loss, terminals: usize) -> String {
    let mut parts = Vec::new();
    if loss.unmerged > 0 {
        parts.push(count(
            loss.unmerged,
            "commit no branch holds",
            "commits no branch holds",
        ));
    }
    if !loss.changes.is_empty() {
        parts.push(count(loss.changes.len(), "changed file", "changed files"));
    }
    if terminals > 0 {
        parts.push(count(terminals, "running terminal", "running terminals"));
    }
    if parts.is_empty() {
        "nothing that isn't elsewhere".to_owned()
    } else {
        parts.join(", ")
    }
}

/// The question deleting the worktree `input` names asks: what it would lose and what runs in
/// it, as its host says off the UI thread; or why it's refused before anyone is asked.
pub(crate) fn question(
    who: &str,
    caller: &Caller,
    input: &WorktreeDeleteInput,
    cx: &mut App,
) -> Task<Result<Question, ControlError>> {
    let doomed = match doomed(caller, input, cx) {
        Ok(doomed) => doomed,
        Err(error) => return Task::ready(Err(error)),
    };
    let force = input.force.unwrap_or(false);
    let inspecting = delete_worktree::inspect(doomed.project.clone(), doomed.id.clone(), cx);
    let who = who.to_owned();
    cx.spawn(async move |_: &mut AsyncApp| {
        let Inspected { loss, terminals } = inspecting.await.map_err(ControlError::git_failed)?;
        refuse_loss(&loss, force)?;
        Ok(Question {
            message: format!("“{who}” wants to delete the worktree “{}”", doomed.name),
            detail: Some(format!(
                "{}. It loses {}.",
                doomed.path.display(),
                losses(&loss, terminals.len())
            )),
            action: "Delete",
        })
    })
}

/// Deletes the worktree `input` names as the Delete Worktree dialog does: its terminals stop,
/// and its branch goes when it was made with it.
pub(crate) fn delete(
    caller: &Caller,
    input: &WorktreeDeleteInput,
    cx: &mut App,
) -> Result<Exec<WorktreeDeleteOutput>, ControlError> {
    let doomed = doomed(caller, input, cx)?;
    let shell = update_shell(cx, |_, _, cx| cx.entity().downgrade())?;
    let force = input.force.unwrap_or(false);
    let inspecting = delete_worktree::inspect(doomed.project.clone(), doomed.id.clone(), cx);
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        let Inspected { loss, .. } = inspecting.await.map_err(ControlError::git_failed)?;
        refuse_loss(&loss, force)?;
        let branch = match (&loss.head, loss.made_here) {
            (Head::Branch(branch), true) => Some(branch.clone()),
            _ => None,
        };
        let Doomed { project, id, path, .. } = doomed;
        let deleting = cx.update(|cx| {
            delete_worktree::delete(shell, project, id, loss, branch.is_some(), cx)
        });
        let removed = deleting.await.map_err(ControlError::git_failed)?;
        if let Some(why) = removed.branch_kept {
            return Err(ControlError::git_failed(format!(
                "The worktree is gone, its branch isn't: {why}"
            )));
        }
        Ok(WorktreeDeleteOutput {
            deleted: path.display().to_string(),
            branch,
        })
    })))
}
