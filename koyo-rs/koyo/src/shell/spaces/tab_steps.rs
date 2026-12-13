//! ⌥↑ and ⌥↓ show the tab before and after the one shown, in the order the tabs are listed
//! (`docs/layout.md`): the pinned pages, the space's loose pages, then the checkouts' tabs. With
//! the tabs on the top rail those are the selected branch's, left to right along it; with them in
//! the sidebar, each branch's of the space shown down its rows, project by project. A folded
//! project's and a collapsed branch's are passed over in the sidebar. As another project or space
//! shown does, the tab shown doesn't take the keyboard, so pressed again they go on from it. Past
//! the first or last there's none to show: the space gives a little and springs back, as at the
//! first or last space; they don't wrap round.

use gpui_kit::{App, Context};

use crate::model::{Loose, Spot, Win};
use crate::settings;
use crate::shell::{Shared, Shell};

/// A tab, in the order they're listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// The pinned page at this place among them.
    Pinned(usize),
    /// The space's loose page at this place among them.
    Loose(usize),
    /// A worktree's tab, as `(project, branch, tab)`.
    Tab(usize, usize, usize),
}

impl Shell {
    /// Shows the tab a `step` before (-1) or after (1) the one shown, as ⌥↑ and ⌥↓ do, leaving
    /// the keyboard where it was. With none of them shown, ⌥↓ shows the first and ⌥↑ the last.
    /// Past the first or last, the space gives a little and settles back.
    pub(super) fn step_tab(&mut self, step: isize, cx: &mut Context<Self>) {
        let rows = self.shared.read(cx).tab_rows(self.win, cx);
        let shown = self.shared.read(cx).row_shown(self.win);
        let here = shown.and_then(|shown| rows.iter().position(|row| *row == shown));
        let to = match here {
            Some(here) => here.checked_add_signed(step).and_then(|to| rows.get(to)),
            None if step > 0 => rows.first(),
            None => rows.last(),
        };
        let Some(&to) = to else {
            self.nudge(step, cx);
            return;
        };
        let by = self.win;
        let moved = self.shared.update(cx, |shared, cx| {
            let workspace = &mut shared.workspace;
            let moved = match to {
                Row::Pinned(at) => workspace.show_pinned(at),
                Row::Loose(at) => workspace.show_loose(by, at),
                Row::Tab(project, branch, tab) => {
                    workspace.select_tab(by, project, branch, tab);
                    true
                }
            };
            if moved {
                cx.notify();
            }
            moved
        });
        if !moved {
            return;
        }
        cx.notify();
    }
}

impl Shared {
    /// The tabs window `by` lists, first to last: the pinned pages, which only the main window
    /// lists, the loose pages it lists, then the checkouts' tabs it lists.
    fn tab_rows(&self, by: Win, cx: &App) -> Vec<Row> {
        let workspace = &self.workspace;
        let mut rows: Vec<Row> = Vec::new();
        if by == Win::Main {
            rows.extend((0..workspace.pinned().len()).map(Row::Pinned));
        }
        let lists = |page: &Loose| {
            (workspace.spot_of(page.key())).is_some_and(|spot| workspace.lists(by, spot))
        };
        let loose = workspace.loose(by).into_iter().enumerate();
        rows.extend(
            loose
                .filter(|(_, page)| lists(page))
                .map(|(at, _)| Row::Loose(at)),
        );
        let tabs = if settings::get(cx).tabs_in_sidebar() {
            self.space_tabs(by, cx)
        } else {
            self.rail_tabs(by)
        };
        rows.extend(tabs.into_iter().filter(|row| match *row {
            Row::Tab(project, branch, tab) => {
                workspace.lists(by, Spot::Checkout(project, branch, tab))
            }
            Row::Pinned(_) | Row::Loose(_) => true,
        }));
        rows
    }

    /// The selected branch's tabs, left to right along the top rail.
    fn rail_tabs(&self, by: Win) -> Vec<Row> {
        let workspace = &self.workspace;
        let (Some(project), Some(unit)) = (workspace.active_project(by), workspace.branch(by))
        else {
            return Vec::new();
        };
        let branch = workspace.projects[project].active_branch(by);
        (0..unit.tabs().len())
            .map(|tab| Row::Tab(project, branch, tab))
            .collect()
    }

    /// The tabs of the space shown down the sidebar's rows, its projects' in the order they're
    /// listed (`project_tabs`).
    fn space_tabs(&self, by: Win, cx: &App) -> Vec<Row> {
        (self.space_projects(by, cx).into_iter())
            .flat_map(|project| self.project_tabs(project, cx))
            .collect()
    }

    /// The tabs of the project at `project` down the sidebar's rows, its branches' in the order
    /// they're listed: none while it's folded, and a collapsed branch's passed over.
    fn project_tabs(&self, project: usize, cx: &App) -> Vec<Row> {
        let held = &self.workspace.projects[project];
        if settings::get(cx).is_folded(&held.key) {
            return Vec::new();
        }
        (held.branches.iter().enumerate())
            .filter(|(_, unit)| !unit.is_collapsed())
            .flat_map(|(branch, unit)| (0..unit.tabs().len()).map(move |tab| (branch, tab)))
            .map(|(branch, tab)| Row::Tab(project, branch, tab))
            .collect()
    }

    /// The tab shown: none while no project's tab is, nor a pinned or a loose page.
    fn row_shown(&self, by: Win) -> Option<Row> {
        let workspace = &self.workspace;
        if let Some(at) = workspace.pinned_shown(by) {
            return Some(Row::Pinned(at));
        }
        match workspace.loose_shown(by) {
            Some(at) => Some(Row::Loose(at)),
            None => (workspace.shown_checkout_tab(by)).map(|(p, b, t)| Row::Tab(p, b, t)),
        }
    }
}
