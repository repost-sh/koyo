//! Acts on projects and worktrees. Each finds its target again by what it's known by before it
//! changes anything, and goes through the host that holds the project's part or the worktree,
//! off the UI thread where a host is asked.

use std::path::PathBuf;

use gpui_kit::Task;
use koyo_app_control::ControlError;
use koyo_git::{NewWorktree, Worktree};
use koyo_workspace_control::{Inspected, Loss, Removed};

use super::super::bounds::{self, Made};
use super::super::targets::{ProjectAt, WorktreeAt};
use super::super::{Seen, main_shell, window_closed};
use crate::control::caller::Sight;
use crate::model::{BranchUnit, Workspace};
use crate::new_worktree::{self, Bases};
use crate::place::Seat;
use crate::delete_worktree;

/// What a new worktree of a project starts from: its branches, as its host reads them off the UI
/// thread, and the branch its main checkout there has checked out.
pub(crate) struct Branching {
    pub reading: Task<Result<Bases, String>>,
    pub current: Option<String>,
}

/// A worktree about to be deleted: what it's called, its checkout, and what deleting it would
/// lose and what runs in it, as its host says off the UI thread.
pub(crate) struct Inspecting {
    pub name: String,
    pub path: PathBuf,
    pub inspected: Task<Result<Inspected, String>>,
}

impl Seen<'_> {
    /// Selects `project` in the window, and the worktree it shows.
    pub fn select_project(&mut self, project: &ProjectAt) -> Result<(), ControlError> {
        let sight = self.sight();
        self.change(|shell, window, cx| {
            let (at, _) = project.find(&shell.workspace, sight)?;
            shell.workspace.show_project(at);
            shell.follow_selection(window, cx);
            cx.notify();
            Ok(())
        })
    }

    /// Moves `project` to place `to` in the sidebar, the last when past it, what's selected
    /// staying so: the main checkouts on this machine, in their order now; to a seat, its
    /// project's part on its host alone.
    pub fn move_project(
        &mut self,
        project: &ProjectAt,
        to: usize,
    ) -> Result<Vec<PathBuf>, ControlError> {
        let sight = self.sight();
        self.change(|shell, _, cx| {
            let (from, part) = project.find(&shell.workspace, sight)?;
            let workspace = &mut shell.workspace;
            let selected = workspace.project().map(|project| project.key.clone());
            let to = to.min(workspace.projects.len() - 1);
            let moved = workspace.projects.remove(from);
            workspace.projects.insert(to, moved);
            let reselected = (selected.as_ref()).and_then(|key| workspace.project_index(key));
            workspace.select_project(reselected);
            shell.save_projects(cx);
            cx.notify();
            Ok(match sight {
                Sight::Whole => shell.workspace.local_paths(),
                Sight::Seat(_) => vec![part.path],
            })
        })
    }

    /// What a new worktree of `project` starts from, as its part's host says.
    pub fn branches(&mut self, project: &ProjectAt) -> Result<Branching, ControlError> {
        let sight = self.sight();
        let (seat, folder, current) = self.read(|shell, _| {
            let (at, seat) = project.find(&shell.workspace, sight)?;
            let held = &shell.workspace.projects[at];
            let current = (held.branches.iter())
                .find(|unit| unit.is_main() && unit.host == seat.host)
                .and_then(|unit| unit.worktree.head.branch())
                .map(str::to_owned);
            Ok((seat, held.name.to_string(), current))
        })?;
        Ok(Branching {
            reading: new_worktree::read_branches(seat, &folder, self.cx),
            current,
        })
    }

    /// Has `project`'s host make the worktree `request` asks for, then shows it in the window:
    /// selected with a chat open on it when `select`, else only listed. Done with the new
    /// checkout, or with why it wasn't made. A seat makes so many, each counted from its making.
    pub fn create_worktree(
        &mut self,
        project: &ProjectAt,
        request: NewWorktree,
        select: bool,
    ) -> Result<Task<Result<Worktree, String>>, ControlError> {
        let (_, shell) = main_shell(self.cx).ok_or_else(window_closed)?;
        let sight = self.sight();
        let (_, seat) = project.find(&shell.read(self.cx).workspace, sight)?;
        let Some(held) = sight.held() else {
            return Ok(new_worktree::create(shell.downgrade(), seat, request, select, self.cx));
        };
        let reserved = bounds::reserve(&held.seat, Made::Worktree, self.cx)?;
        let creating = new_worktree::create(shell.downgrade(), seat, request, select, self.cx);
        Ok(self.cx.spawn(async move |cx| {
            let made = creating.await;
            cx.update(|cx| match &made {
                Ok(made) => reserved.made(made.path.display().to_string(), cx),
                Err(_) => reserved.failed(cx),
            });
            made
        }))
    }

    /// Selects `worktree` in the window, its project with it.
    pub fn select_worktree(&mut self, worktree: &WorktreeAt) -> Result<(), ControlError> {
        let sight = self.sight();
        self.change(|shell, window, cx| {
            let (project, branch) = worktree.find(&shell.workspace, sight)?;
            shell.workspace.select_branch(project, branch);
            shell.follow_selection(window, cx);
            cx.notify();
            Ok(())
        })
    }

    /// Asks `worktree`'s host what deleting it would lose; refused for a main checkout.
    pub fn inspect_worktree(&mut self, worktree: &WorktreeAt) -> Result<Inspecting, ControlError> {
        let sight = self.sight();
        let (project, id, name, path) = self.read(|shell, _| {
            let (project, unit) = deletable(&shell.workspace, worktree, sight)?;
            let (id, name) = (unit.id.clone(), unit.name().to_string());
            Ok((project, id, name, unit.worktree.path.clone()))
        })?;
        Ok(Inspecting {
            name,
            path,
            inspected: delete_worktree::inspect(project, id, self.cx),
        })
    }

    /// Deletes `worktree` as the Delete Worktree dialog does, held to `loss`, what its host said
    /// deleting it loses: its terminals stop, and its branch goes when `delete_branch`.
    pub fn delete_worktree(
        &mut self,
        worktree: &WorktreeAt,
        loss: Loss,
        delete_branch: bool,
    ) -> Result<Task<Result<Removed, String>>, ControlError> {
        let (_, shell) = main_shell(self.cx).ok_or_else(window_closed)?;
        let sight = self.sight();
        let (project, id) = {
            let (project, unit) = deletable(&shell.read(self.cx).workspace, worktree, sight)?;
            (project, unit.id.clone())
        };
        let deleting = delete_worktree::delete(shell.downgrade(), project, id, loss, delete_branch, self.cx);
        Ok(deleting)
    }
}

/// `worktree` in `workspace`, and its project's main checkout on its host, which deleting it
/// goes through; refused for a project's main checkout, which git can't delete.
fn deletable<'a>(
    workspace: &'a Workspace,
    worktree: &WorktreeAt,
    sight: &Sight,
) -> Result<(Seat, &'a BranchUnit), ControlError> {
    let (project, branch) = worktree.find(workspace, sight)?;
    let project = &workspace.projects[project];
    let unit = &project.branches[branch];
    if unit.is_main() {
        return Err(ControlError::invalid_input(
            "That's the project's main checkout, which git can't delete; project_remove takes the project out of the sidebar.",
        ));
    }
    let seat = (project.part(&unit.host))
        .map(|part| part.seat.clone())
        .ok_or_else(|| ControlError::not_found("No host holds that worktree's project."))?;
    Ok((seat, unit))
}
