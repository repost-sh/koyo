//! Lists and reads: what the window shows, as the operations' outputs describe it, of what the
//! caller sees.

use koyo_app_control::ControlError;
use koyo_app_control::ops::app::Selected;
use koyo_app_control::ops::shared::{PanePlace, ProjectInfo, WorktreeInfo};
use koyo_app_control::ops::tab::TabListOutput;

use super::Seen;
use super::info;
use super::targets::{PaneAt, ProjectAt, WorktreeAt};
use crate::control::activity::ActivityEntry;
use crate::control::policy;

impl Seen<'_> {
    /// Every project, with its worktrees, as `project_list` lists them.
    pub fn projects(&self) -> Result<Vec<ProjectInfo>, ControlError> {
        self.read(|shell, _| {
            let projects = 0..shell.workspace.projects.len();
            Ok(projects.filter_map(|at| info::project(shell, at)).collect())
        })
    }

    /// `project`, as `project_list` lists it.
    pub fn project_info(&self, project: &ProjectAt) -> Result<ProjectInfo, ControlError> {
        self.read(|shell, _| {
            let (at, _) = project.find(&shell.workspace)?;
            info::project(shell, at).ok_or_else(|| ControlError::not_found("The project went."))
        })
    }

    /// `worktree`, as `project_list` lists it, and the path its project is named by.
    pub fn worktree_info(&self, worktree: &WorktreeAt) -> Result<(String, WorktreeInfo), ControlError> {
        self.read(|shell, _| {
            let (project, branch) = worktree.find(&shell.workspace)?;
            let listed = info::worktree_at(shell, (project, branch))
                .ok_or_else(|| ControlError::not_found("The worktree went away."))?;
            Ok((info::project_path(&shell.workspace.projects[project]), listed))
        })
    }

    /// The tabs of `worktree`, or of every worktree, the person's own pages listed apart, as
    /// `tab_list` lists them.
    pub fn tabs(&mut self, worktree: Option<&WorktreeAt>) -> Result<TabListOutput, ControlError> {
        self.change(|shell, window, cx| {
            let workspace = &shell.workspace;
            let units = match worktree {
                Some(worktree) => vec![worktree.find(workspace)?],
                None => (workspace.projects.iter().enumerate())
                    .flat_map(|(at, project)| {
                        (0..project.branches.len()).map(move |branch| (at, branch))
                    })
                    .collect(),
            };
            Ok(info::tabs(shell, &units, window, cx))
        })
    }

    /// Where `pane` is: its tab's index and its worktree.
    pub fn place(&self, pane: PaneAt) -> Result<PanePlace, ControlError> {
        self.read(|shell, _| info::place(shell, pane.id()))
    }

    /// What's selected in the window, as `app_status` says it: the project, the worktree and the
    /// pane with the keyboard; nothing while the window is closed.
    pub fn selected(&mut self) -> Selected {
        let selected = self.change(|shell, window, cx| {
            let workspace = &shell.workspace;
            Ok(Selected {
                project: workspace.project().map(info::project_path),
                worktree: (workspace.branch()).map(|unit| unit.worktree.path.display().to_string()),
                pane: shell.focused_pane(window, cx),
            })
        });
        selected.unwrap_or_default()
    }

    /// The activity log, newest first, `limit` entries at most: every client's for an agent
    /// Koyo runs, in a terminal or a chat, and a client's own for any other; and whether it's
    /// the caller's own alone.
    pub fn activity(&self, limit: usize) -> (Vec<ActivityEntry>, bool) {
        let only_yours = self.caller.external();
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
