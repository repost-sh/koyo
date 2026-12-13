//! Lists and reads: what the window shows, as the operations' outputs describe it, of what the
//! caller sees.

use koyo_app_control::ControlError;
use koyo_app_control::ops::app::Selected;
use koyo_app_control::ops::shared::{PanePlace, ProjectInfo, WorktreeInfo};
use koyo_app_control::ops::tab::TabListOutput;

use super::Seen;
use super::info;
use super::sight::{project_path, sees_at, sees_unit, seat_unit};
use super::targets::{PaneAt, ProjectAt, WorktreeAt};
use crate::control::activity::ActivityEntry;
use crate::control::policy;

impl Seen<'_> {
    /// Every project, with its worktrees, as `project_list` lists them, of the caller's sight: a
    /// seat's own project, with its own worktree.
    pub fn projects(&self) -> Result<Vec<ProjectInfo>, ControlError> {
        let sight = self.sight();
        self.read(|shell, _| {
            let workspace = &shell.workspace;
            let projects: Vec<usize> = match sight.held() {
                None => (0..workspace.projects.len()).collect(),
                Some(held) => vec![seat_unit(workspace, held)?.0],
            };
            Ok(projects.into_iter().filter_map(|at| info::project(shell, at, sight)).collect())
        })
    }

    /// `project`, as `project_list` lists it.
    pub fn project_info(&self, project: &ProjectAt) -> Result<ProjectInfo, ControlError> {
        let sight = self.sight();
        self.read(|shell, _| {
            let (at, _) = project.find(&shell.workspace, sight)?;
            info::project(shell, at, sight).ok_or_else(|| ControlError::not_found("The project went."))
        })
    }

    /// `worktree`, as `project_list` lists it, and the path its project is named by.
    pub fn worktree_info(&self, worktree: &WorktreeAt) -> Result<(String, WorktreeInfo), ControlError> {
        let sight = self.sight();
        self.read(|shell, _| {
            let (project, branch) = worktree.find(&shell.workspace, sight)?;
            let listed = info::worktree_at(shell, (project, branch))
                .ok_or_else(|| ControlError::not_found("The worktree went away."))?;
            Ok((project_path(&shell.workspace.projects[project], sight), listed))
        })
    }

    /// The tabs of `worktree`, or of every worktree, as `tab_list` lists them: those in the
    /// caller's sight, the person's own pages listed apart to a caller of this Mac.
    pub fn tabs(&mut self, worktree: Option<&WorktreeAt>) -> Result<TabListOutput, ControlError> {
        let sight = self.sight();
        self.change(|shell, window, cx| {
            let workspace = &shell.workspace;
            let units = match (worktree, sight.held()) {
                (Some(worktree), _) => vec![worktree.find(workspace, sight)?],
                (None, Some(held)) => vec![seat_unit(workspace, held)?],
                (None, None) => (workspace.projects.iter().enumerate())
                    .flat_map(|(at, project)| {
                        (0..project.branches.len()).map(move |branch| (at, branch))
                    })
                    .collect(),
            };
            Ok(info::tabs(shell, (&units, sight), window, cx))
        })
    }

    /// Where `pane` is: its tab's index and its worktree.
    pub fn place(&self, pane: PaneAt) -> Result<PanePlace, ControlError> {
        let sight = self.sight();
        self.read(|shell, _| {
            let at = pane.find(&shell.workspace, sight)?;
            Ok(info::place_at(shell, pane.id(), at, sight))
        })
    }

    /// What's selected in the window, as `app_status` says it: the project, the worktree and the
    /// pane with the keyboard, each while it's in the caller's sight; nothing while the window
    /// is closed.
    pub fn selected(&mut self) -> Selected {
        let sight = self.sight();
        let selected = self.change(|shell, window, cx| {
            let workspace = &shell.workspace;
            let unit = workspace.branch().filter(|unit| sees_unit(sight, unit));
            let project = workspace.project().filter(|project| {
                sight.held().is_none_or(|held| project.branches.iter().any(|unit| unit.seat() == held.seat))
            });
            let focused = shell.focused_pane(window, cx).filter(|pane| {
                (workspace.find_pane(|found| found.id == *pane)).is_some_and(|(at, _)| sees_at(workspace, sight, at))
                    || sight.held().is_none()
            });
            Ok(Selected {
                project: project.map(|project| project_path(project, sight)),
                worktree: unit.map(|unit| unit.worktree.path.display().to_string()),
                pane: focused,
            })
        });
        selected.unwrap_or_default()
    }

    /// The activity log, newest first, `limit` entries at most: every client's for an agent
    /// Koyo runs here, in a terminal or a chat, and a client's own for any other, a chat on a
    /// server among them; and whether it's the caller's own alone.
    pub fn activity(&self, limit: usize) -> (Vec<ActivityEntry>, bool) {
        let only_yours = self.caller.external() || self.caller.sight.held().is_some();
        let key = self.caller.key();
        let entries = policy::activity(self.cx)
            .filter(|entry| !only_yours || entry.client == key)
            .take(limit)
            .cloned()
            .collect();
        (entries, only_yours)
    }

    /// Whether what a call opens is shown: as it asks, else as the person set what agents open
    /// to show.
    pub fn shows(&self, asked: Option<bool>) -> bool {
        policy::shows(asked, self.cx)
    }
}
