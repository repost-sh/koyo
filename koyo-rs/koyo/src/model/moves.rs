//! Moving tabs between checkouts: a tab dragged from one checkout's list in the sidebar to
//! another's, a page unpinned or a loose page settling on one. And a project put in another
//! place among its space's, and a project's worktrees put in the order the person drags them
//! into (`docs/sidebar.md` 5). Tabs and panes moving on one checkout are its tab group's
//! (`group.rs`).

use super::{BranchUnit, PaneKind, Project, Tab, Win, Workspace};
use crate::place::{Key, WorktreeId};

impl Workspace {
    /// Moves the tab at `from`, as `(project, branch, tab)`, to the checkout `to`, as
    /// `(project, branch)`, at `at` among its tabs, held by `by`, which shows it there. False
    /// when it's on that checkout already, either isn't there, or it holds its checkout's Editor
    /// or terminal group, which show that checkout's folder and stay with it.
    pub fn move_tab_to_checkout(
        &mut self,
        by: Win,
        (project, branch, tab): (usize, usize, usize),
        to: (usize, usize),
        at: usize,
    ) -> bool {
        let stays = |held: &Tab| {
            held.any_pane(&|pane| matches!(pane.kind(), PaneKind::Editor | PaneKind::TerminalGroup))
        };
        if (project, branch) == to || self.tab((project, branch, tab)).is_some_and(stays) {
            return false;
        }
        self.settle(by, to, at, |workspace| {
            workspace.unit_mut(project, branch)?.close(tab)
        })
    }

    /// Puts the tab `take` hands over among the tabs of the checkout `to`, as
    /// `(project, branch)`, at `place` or after them, held by `by`, which shows it there: a tab
    /// from another checkout, a page unpinned, a loose page. False when the checkout isn't there,
    /// when nothing's taken, or when there was nothing to take.
    pub(super) fn settle(
        &mut self,
        by: Win,
        to: (usize, usize),
        place: usize,
        take: impl FnOnce(&mut Self) -> Option<Tab>,
    ) -> bool {
        if self.unit_mut(to.0, to.1).is_none() {
            return false;
        }
        let Some(tab) = take(self) else {
            return false;
        };
        let Some(unit) = self.unit_mut(to.0, to.1) else {
            return false;
        };
        let place = unit.insert(place, tab, by);
        self.select_tab(by, to.0, to.1, place);
        true
    }

    /// Takes the tab at `at`, as `(project, branch, tab)`, off its checkout, if its single pane
    /// is a page: the tab, and its project's key, whose profile its page keeps. What the pinned
    /// and the loose pages take.
    pub(super) fn take_page_tab(&mut self, at: (usize, usize, usize)) -> Option<(Tab, Option<Key>)> {
        if !self.is_page_tab(at) {
            return None;
        }
        let project = Some(self.projects.get(at.0)?.key.clone());
        Some((self.unit_mut(at.0, at.1)?.close(at.2)?, project))
    }
}

impl Workspace {
    /// Moves a project among those of `group`, a space's, given by their places in the order
    /// its tiles show them: the one in slot `from` goes to slot `to`, the others of the group
    /// closing up, and every project outside it keeps its place. The project selected stays
    /// selected. False, and nothing changes, when there's no such slot or it's the same one.
    pub fn move_project_among(&mut self, group: &[usize], from: usize, to: usize) -> bool {
        let known = group.iter().all(|place| *place < self.projects.len());
        if from == to || from >= group.len() || to >= group.len() || !known {
            return false;
        }
        let selected = self.project(Win::Main).map(|project| project.key.clone());
        let mut order = group.to_vec();
        let moved = order.remove(from);
        order.insert(to, moved);
        let mut places = group.to_vec();
        places.sort_unstable();
        let mut projects: Vec<_> = std::mem::take(&mut self.projects)
            .into_iter()
            .map(Some)
            .collect();
        let moving: Vec<_> = (order.iter())
            .map(|place| projects[*place].take())
            .collect();
        for (place, project) in places.into_iter().zip(moving) {
            projects[place] = project;
        }
        self.projects = projects.into_iter().flatten().collect();
        let reselected = selected.and_then(|id| self.project_index(&id));
        self.select_project(reselected);
        true
    }
}

impl Workspace {
    /// Moves the worktree of `project` at `from` to where the one at `to` is, the others closing
    /// up; the worktree selected stays selected. False, and nothing changes, when there's no
    /// such worktree or it's the same one.
    pub fn move_worktree(&mut self, project: usize, from: usize, to: usize) -> bool {
        let Some(project) = self.projects.get_mut(project) else {
            return false;
        };
        let count = project.branches.len();
        if from == to || from >= count || to >= count {
            return false;
        }
        let selected = project.selected_ids();
        let moved = project.branches.remove(from);
        project.branches.insert(to, moved);
        project.reselect(selected);
        true
    }
}

impl Project {
    /// The worktree each window selected, by its id, as [`Project::reselect`] takes them.
    pub(super) fn selected_ids(&mut self) -> Vec<Option<WorktreeId>> {
        let units = &self.branches;
        (self.active_branch.each_mut())
            .map(|at| units.get(*at).map(|unit| unit.id.clone()))
            .collect()
    }

    /// Each window selects the worktree it had selected again, wherever it's listed now; a main
    /// checkout once it's gone.
    pub(super) fn reselect(&mut self, selected: Vec<Option<WorktreeId>>) {
        let units = &self.branches;
        let main = units.iter().position(BranchUnit::is_main).unwrap_or(0);
        for (at, id) in self.active_branch.each_mut().zip(selected) {
            let found = id.and_then(|id| units.iter().position(|unit| unit.id == id));
            *at = found.unwrap_or(main);
        }
    }

    /// Its worktrees, by their ids, in the order they're listed.
    pub fn worktree_ids(&self) -> Vec<WorktreeId> {
        (self.branches.iter())
            .map(|unit| unit.id.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::model::Win;
    use crate::model::Workspace;
    use crate::place::Seat;

    #[test]
    fn a_project_moves_among_its_spaces_and_the_others_keep_their_places() {
        let paths: Vec<std::path::PathBuf> = (["a", "x", "b", "c", "y"].iter())
            .map(|name| format!("/src/{name}").into())
            .collect();
        let mut workspace = Workspace::of_stand_ins(paths.into_iter().map(Seat::here));
        workspace.select_project(Some(2));
        let names = |workspace: &Workspace| -> Vec<String> {
            (workspace.projects.iter())
                .map(|project| project.name.to_string())
                .collect()
        };
        let space = [0, 2, 3];
        assert!(workspace.move_project_among(&space, 0, 2));
        assert_eq!(names(&workspace), ["b", "x", "c", "a", "y"]);
        let selected = workspace
            .project(Win::Main)
            .map(|project| project.name.to_string());
        assert_eq!(selected.as_deref(), Some("b"), "the same project, moved");
        assert!(workspace.move_project_among(&space, 2, 0));
        assert_eq!(names(&workspace), ["a", "x", "b", "c", "y"]);
        assert!(!workspace.move_project_among(&space, 1, 1), "where it is");
        assert!(!workspace.move_project_among(&space, 1, 3), "no such slot");
        assert!(
            !workspace.move_project_among(&[0, 9], 0, 1),
            "no such project"
        );
        assert_eq!(names(&workspace), ["a", "x", "b", "c", "y"]);
    }
}
