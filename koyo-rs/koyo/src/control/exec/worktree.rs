//! Worktrees: the branches a new one can start from, making one as the New Worktree dialog
//! does, selecting one, and deleting one as the Delete Worktree dialog does, refusing what
//! would lose work unless forced. Each goes through the host that holds the project or the
//! worktree, off the UI thread, on the target its resolver found, found again after each wait.

use gpui_kit::Task;
use koyo_app_control::ControlError;
use koyo_app_control::ops::shared::count;
use koyo_app_control::ops::worktree::{
    Branch, NewWorktree, WorktreeBranchesOutput, WorktreeCreateInput, WorktreeCreateOutput,
    WorktreeDeleteInput, WorktreeDeleteOutput, WorktreeSelectInput, WorktreeSelectOutput,
};
use koyo_git::Ref;
use koyo_workspace_control::{Head, Inspected, Loss};
use serde_json::Value;

use super::super::confirm::Question;
use super::{Exec, output};
use crate::control::seen::{Branching, Inspecting, Later, Seen};
use crate::new_worktree;

/// The branches a new worktree of the project `selector` names can start from, and how it'd be
/// named; left out, the caller's project, else the selected one.
pub(crate) fn branches(seen: &mut Seen, selector: Option<&str>) -> Result<Exec, ControlError> {
    let project = seen.project(selector)?;
    let Branching { reading, current } = seen.branches(&project)?;
    Ok(Exec::Later(seen.later(async move |_: &mut Later| {
        let branches = reading.await.map_err(ControlError::git_failed)?;
        let mut listed: Vec<Branch> = (branches.branches.iter())
            .map(|branch| Branch {
                name: branch.to_string(),
                remote: matches!(branch, Ref::Remote { .. }),
                current: matches!(branch, Ref::Local(name) if Some(name) == current.as_ref()),
            })
            .collect();
        listed.sort_by_key(|branch| branch.remote);
        output(&WorktreeBranchesOutput {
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
/// it when `select` says, or as the person set what agents open to show. Its project is found
/// again once its branches are read, so it's made where it was asked whatever moved meanwhile.
pub(crate) fn create(seen: &mut Seen, input: WorktreeCreateInput) -> Result<Exec, ControlError> {
    let project = seen.project(input.project.as_deref())?;
    let existing = input.existing.unwrap_or(false);
    if existing && input.base.is_none() {
        return Err(ControlError::invalid_input(
            "Name the branch to work on as `base` when `existing` is true.",
        ));
    }
    let select = seen.shows(input.select);
    let Branching { reading, .. } = seen.branches(&project)?;
    Ok(Exec::Later(seen.later(async move |later: &mut Later| {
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
        let creating = later.update(|seen| seen.create_worktree(&project, request, select))?;
        let worktree = creating.await.map_err(ControlError::git_failed)?;
        let branch = match worktree.head {
            koyo_git::Head::Branch(branch) | koyo_git::Head::Detached(branch) => branch,
        };
        output(&WorktreeCreateOutput {
            worktree: NewWorktree {
                path: worktree.path.display().to_string(),
                branch,
            },
        })
    })))
}

/// Selects the worktree `input` names.
pub(crate) fn select(seen: &mut Seen, input: &WorktreeSelectInput) -> Result<Value, ControlError> {
    let worktree = seen.worktree(Some(&input.worktree), input.project.as_deref())?;
    seen.select_worktree(&worktree)?;
    let (project, worktree) = seen.worktree_info(&worktree)?;
    output(&WorktreeSelectOutput { project, worktree })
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
    .with_details(serde_json::json!({ "changes": loss.changes, "unmerged": loss.unmerged })))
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
    seen: &mut Seen,
    who: &str,
    input: &WorktreeDeleteInput,
) -> Task<Result<Question, ControlError>> {
    let inspecting = seen
        .worktree(Some(&input.worktree), None)
        .and_then(|worktree| seen.inspect_worktree(&worktree));
    let Inspecting { name, path, inspected } = match inspecting {
        Ok(inspecting) => inspecting,
        Err(error) => return Task::ready(Err(error)),
    };
    let force = input.force.unwrap_or(false);
    let who = who.to_owned();
    seen.later(async move |_: &mut Later| {
        let Inspected { loss, terminals } = inspected.await.map_err(ControlError::git_failed)?;
        refuse_loss(&loss, force)?;
        Ok(Question {
            message: format!("“{who}” wants to delete the worktree “{name}”"),
            detail: Some(format!(
                "{}. It loses {}.",
                path.display(),
                losses(&loss, terminals.len())
            )),
            action: "Delete",
        })
    })
}

/// Deletes the worktree `input` names as the Delete Worktree dialog does: its terminals stop,
/// and its branch goes when it was made with it. The worktree is found again once its host has
/// said what deleting it loses.
pub(crate) fn delete(seen: &mut Seen, input: &WorktreeDeleteInput) -> Result<Exec, ControlError> {
    let worktree = seen.worktree(Some(&input.worktree), None)?;
    let Inspecting { path, inspected, .. } = seen.inspect_worktree(&worktree)?;
    let force = input.force.unwrap_or(false);
    Ok(Exec::Later(seen.later(async move |later: &mut Later| {
        let Inspected { loss, .. } = inspected.await.map_err(ControlError::git_failed)?;
        refuse_loss(&loss, force)?;
        let branch = match (&loss.head, loss.made_here) {
            (Head::Branch(branch), true) => Some(branch.clone()),
            _ => None,
        };
        let made_with = branch.is_some();
        let deleting = later.update(|seen| seen.delete_worktree(&worktree, loss, made_with))?;
        let removed = deleting.await.map_err(ControlError::git_failed)?;
        if let Some(why) = removed.branch_kept {
            return Err(ControlError::git_failed(format!(
                "The worktree is gone, its branch isn't: {why}"
            )));
        }
        output(&WorktreeDeleteOutput {
            deleted: path.display().to_string(),
            branch,
        })
    })))
}
