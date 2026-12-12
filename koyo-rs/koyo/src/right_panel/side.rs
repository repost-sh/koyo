//! What each worktree's panel shows: one of its views (`Shell::views_at`), open or closed. Each
//! worktree keeps its own, so going to another finds that one's panel as it was left there. The
//! panel's actions act on the selected worktree's, and a worktree's buttons on that worktree's;
//! one for a view a worktree hasn't does nothing there. It's beside the worktree's own tabs
//! alone: the Settings tab and a pinned or a loose page, which are no worktree's, have none
//! beside them.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, Div, InteractiveElement as _};

use super::{RightPanel, ShowFiles, ToggleChanges, ToggleEnvironment, ToggleFiles, View};
use crate::place::Seat;
use crate::shell::{Shell, ToggleRightPanel};

/// What a worktree's panel shows: the view it was last on, and whether it's open on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Side {
    pub open: bool,
    pub view: View,
}

impl RightPanel {
    /// What the panel of the worktree at `seat` shows: closed on its first view until it's opened
    /// (`follow_selection`).
    pub(super) fn side(&self, seat: &Seat) -> Side {
        self.sides.get(seat).copied().unwrap_or_default()
    }

    /// What the selected worktree's panel shows.
    pub(super) fn selected_side(&self) -> Side {
        (self.selected.as_ref()).map_or_else(Side::default, |seat| self.side(seat))
    }

    /// Whether the selected checkout's panel is open on `view`.
    pub fn shows(&self, view: View) -> bool {
        self.selected_side() == Side { open: true, view }
    }

    /// What the selected checkout's panel shows, while it's open.
    pub fn shown_view(&self) -> Option<View> {
        let side = self.selected_side();
        side.open.then_some(side.view)
    }

    /// Whether the worktree at `seat` is the selected one, its panel open on `view`.
    pub fn shows_in(&self, seat: &Seat, view: View) -> bool {
        self.selected.as_ref() == Some(seat) && self.shows(view)
    }
}

impl Shell {
    /// What the window does with the right panel's actions and drags.
    pub fn handle_right_panel(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ToggleRightPanel, _, cx| {
            let side = this.right_panel.selected_side();
            this.toggle(side.view, cx);
        }))
        .on_action(cx.listener(|this, _: &ShowFiles, _, cx| this.show(View::Files, cx)))
        .on_action(cx.listener(|this, _: &ToggleChanges, _, cx| this.toggle(View::Changes, cx)))
        .on_action(cx.listener(|this, _: &ToggleFiles, _, cx| this.toggle(View::Files, cx)))
        .on_action(cx.listener(|this, _: &ToggleEnvironment, _, cx| {
            this.toggle(View::Environment, cx);
        }))
        .map(|root| Self::handle_go_to_file(root, cx))
        .map(|root| Self::handle_symbols(root, cx))
        .map(|root| Self::handle_files(root, cx))
        .on_drag_move(cx.listener(Self::resize_right_panel))
    }

    /// Opens or closes the panel of the worktree at `seat`, on `view` or on what it was last
    /// on. Opened, the person is in it, and what takes keys in what it shows has the keyboard
    /// (`RightPanel::keys`).
    pub(super) fn set_side(
        &mut self,
        seat: Seat,
        open: bool,
        view: Option<View>,
        cx: &mut Context<Self>,
    ) {
        let panel = &mut self.right_panel;
        let side = panel.sides.entry(seat).or_default();
        side.open = open;
        side.view = view.unwrap_or(side.view);
        panel.focus = open;
        panel.entered = open;
        cx.notify();
    }

    /// Opens or closes the selected worktree's panel, as `set_side` does.
    fn set_open(&mut self, open: bool, view: Option<View>, cx: &mut Context<Self>) {
        if let Some(seat) = self.right_panel.selected.clone() {
            self.set_side(seat, open, view, cx);
        }
    }

    /// Shows `view` in the selected worktree's panel, opening it if it's closed, as `set_side`
    /// does, if its panel has that view; the Settings tab and a pinned or a loose page, which
    /// the panel isn't drawn beside, are left for the worktree's tab.
    pub(crate) fn show(&mut self, view: View, cx: &mut Context<Self>) {
        let at = self.workspace.selected_checkout();
        if at.is_some_and(|at| self.views_at(at).contains(&view)) {
            self.set_open(true, Some(view), cx);
        }
        self.workspace.leave_apart();
        cx.notify();
    }

    /// Whether the selected checkout's panel has a place in the window: not beside the Settings
    /// tab, a pinned or a loose page, which are no checkout's.
    pub(crate) fn has_right_panel(&self) -> bool {
        self.workspace.checkout_shown()
    }

    /// Closes the selected checkout's panel if it's there showing `view`, and shows `view`
    /// otherwise.
    fn toggle(&mut self, view: View, cx: &mut Context<Self>) {
        if self.has_right_panel() && self.right_panel.shows(view) {
            self.close_right_panel(cx);
        } else {
            self.show(view, cx);
        }
    }

    /// Closes the selected checkout's panel, whatever it shows. The person in it is in the tab
    /// shown again, which has the keyboard back.
    pub(crate) fn close_right_panel(&mut self, cx: &mut Context<Self>) {
        let was_in = self.in_panel();
        self.set_open(false, None, cx);
        if was_in {
            self.keys_to_shown_tab(cx);
        }
    }

    /// What a worktree's button for `view` does: on the selected worktree, what `toggle` does;
    /// on another, at `at`, as `(project, branch)`, shows `view` in its panel and selects it.
    pub(crate) fn toggle_in(
        &mut self,
        (project, branch): (usize, usize),
        view: View,
        cx: &mut Context<Self>,
    ) {
        if !self.views_at((project, branch)).contains(&view) {
            return;
        }
        let seat = self.workspace.projects[project].branches[branch].seat();
        if self.right_panel.selected.as_ref() == Some(&seat) {
            self.toggle(view, cx);
        } else {
            self.set_side(seat, true, Some(view), cx);
            self.workspace.select_branch(project, branch);
        }
    }
}
