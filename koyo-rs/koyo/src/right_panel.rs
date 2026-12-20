//! The right panel: the Environment panel (`environment`, `docs/cloud.md` 6.3) right of the
//! panes of a worktree in Cloud whose agent sets its project's environment up (`sets_up`), left
//! of the chat's details while they're open (`shell/chat_details.rs`). A checkout's changes and
//! files are its Editor's (`crate::editor`). Each such worktree keeps its panel while it's in the
//! sidebar, and whether it's open, one for every window (`Environments`), so leaving it and coming
//! back finds it as it was left; each window keeps how it shows it (`RightPanel`). Its
//! button in the header of each of the worktree's chats and terminals (`button`) and
//! `layout_set` open and close it, the one in its own header closes it, and Set Up Environment
//! opens it as it makes the worktree. Its left edge, dragged, sizes it, kept in settings once
//! it's let go. It takes no key: a press in it, or the pointer over it while focus follows the
//! mouse, puts the person in it (`shell/entering.rs`), and the keyboard stays where it was. It
//! follows the shell after each change to it rather than while it's drawn, so nothing is made
//! mid-frame.

use std::collections::{HashMap, HashSet};
use std::mem;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, DragMoveEvent, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Styled as _, Window, div, px,
};
use koyo_workspace_control::environment::sets_up;

use crate::place::Seat;
use crate::settings;
use crate::shell::{Shared, Shell};
use crate::theme;
use environment::Held;

gpui_kit::actions!(right_panel, [ToggleEnvironment]);

/// The drag payload while the panel's left edge is being dragged.
#[derive(Clone)]
struct EnvironmentResize;

/// The Environment panel of each worktree in Cloud setting its project's environment up, as the
/// app holds them for every window: whether each is open, and each once it's made.
#[derive(Default)]
pub struct Environments {
    /// The worktrees whose panel is open, by where they are.
    open: HashSet<Seat>,
    /// The panel of each worktree in Cloud setting its project's environment up, once it's made,
    /// by where it is.
    held: HashMap<Seat, Held>,
}

impl Environments {
    /// The panel of the worktree at `seat`, once it's made.
    #[cfg(test)]
    pub(crate) fn environment_at(
        &self,
        seat: &Seat,
    ) -> Option<&Entity<environment::EnvironmentPanel>> {
        self.held.get(seat).map(|held| &held.panel)
    }
}

/// The right panel as one window shows it.
#[derive(Default)]
pub struct RightPanel {
    /// The worktree the window selects, if it has a panel, as the panels were last told.
    selected: Option<Seat>,
    /// The widest the panel could be at the last frame and leave the panes room.
    widest: f32,
    /// How wide what's right of the panel was at the last frame: the chat's details, if shown.
    right_of: f32,
    /// The panel's width while its edge is dragged, before it's saved.
    dragged: Option<f32>,
    /// Whether the person is in the panel: since it opened, a press in it or the pointer over
    /// it, until they're in a pane again (`shell/entering.rs`). It counts while the panel's open
    /// (`Shell::in_panel`).
    entered: bool,
}

impl RightPanel {
    /// Whether the panel of the worktree the window selects is open, of `environments`.
    pub fn shows(&self, environments: &Environments) -> bool {
        (self.selected.as_ref()).is_some_and(|seat| environments.open.contains(seat))
    }

    /// Whether the person is in the panel, if it's open.
    pub fn entered(&self) -> bool {
        self.entered
    }

    /// The person is in the panel; whether they weren't.
    pub fn enter(&mut self) -> bool {
        !mem::replace(&mut self.entered, true)
    }

    /// The person is in a pane; whether they were in the panel.
    pub fn leave(&mut self) -> bool {
        mem::replace(&mut self.entered, false)
    }

    /// The panel beside the tab shown, of `shared`'s panels, while it's open and `shown`, with
    /// `room` what's left of it (the left gutter and the sidebar, or in compact mode the gutter
    /// alone) and right of it (the chat's details), and `hears` what hears the pointer over it:
    /// its hairline brighter while the person is in it, dimmed while they aren't.
    pub fn render(
        &mut self,
        (shared, shown): (&Entity<Shared>, bool),
        ((left, right), hears): ((f32, f32), AnyElement),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Div> {
        let here = self.entered;
        self.right_of = right;
        self.widest = window.viewport_size().width.as_f32()
            - theme::GUTTER
            - left
            - right
            - theme::CHAT_MIN_WIDTH;
        let environments = &shared.read(cx).environments;
        if !(shown && self.shows(environments)) {
            return None;
        }
        let panel = environments.held.get(self.selected.as_ref()?)?.panel.clone();
        let width = self.width(cx);
        let p = theme::palette(cx);
        Some(
            div()
                .h_full()
                .flex_shrink_0()
                .flex()
                .child(theme::card::seam("environment-resize", true, EnvironmentResize))
                .child(
                    theme::card::island(p)
                        .debug_selector(|| "environment-island".to_owned())
                        .when(here, |island| island.border_color(p.focus_line))
                        .h_full()
                        .w(px(width))
                        .flex_shrink_0()
                        .child(hears)
                        .child(panel.into_any_element())
                        .when(!here, |island| island.child(theme::card::away(p.away))),
                ),
        )
    }

    /// The panel's width as set, or as its edge is being dragged, within its limits, unless the
    /// window is too narrow for that and the panes both.
    fn width(&self, cx: &App) -> f32 {
        let set = settings::get(cx).environment_width;
        (self.dragged.unwrap_or(set))
            .clamp(theme::ENVIRONMENT_MIN_WIDTH, theme::ENVIRONMENT_MAX_WIDTH)
            .min(self.widest)
            .max(theme::ENVIRONMENT_MIN_WIDTH)
    }

    /// Whether the panel's edge is being dragged.
    pub(crate) fn is_dragged(&self) -> bool {
        self.dragged.is_some()
    }

    /// Saves the width the panel's edge was dragged to, once it's let go.
    pub(crate) fn let_go(&mut self, cx: &mut App) {
        if self.dragged.is_none() {
            return;
        }
        let width = self.width(cx);
        self.dragged = None;
        settings::update(cx, |settings| settings.environment_width = width);
    }
}

impl Shared {
    /// Whether the worktree at `at`, as `(project, branch)`, has an Environment panel: one in
    /// Cloud an agent sets its project's environment up in.
    pub(crate) fn has_environment(&self, (project, branch): (usize, usize)) -> bool {
        let unit = self.workspace.unit(project, branch);
        unit.is_some_and(|unit| sets_up(unit.container.as_ref(), unit.worktree.head.branch()))
    }

    /// Lets go of the panels of worktrees gone from the sidebar. Says how many.
    pub(crate) fn let_go_of_environments_gone(&mut self) -> usize {
        let (panels, workspace) = (&mut self.environments, &self.workspace);
        let listed = |seat: &Seat| workspace.unit_at(seat).is_some();
        let before = panels.held.len();
        (panels.held).retain(|seat, _| listed(seat));
        (panels.open).retain(|seat| listed(seat));
        before - panels.held.len()
    }
}

impl Shell {
    /// Where the worktree the window selects is, if it has an Environment panel.
    fn environment_selected(&self, cx: &App) -> Option<Seat> {
        let shared = self.shared.read(cx);
        (shared.workspace.selected_checkout(self.win)).filter(|at| shared.has_environment(*at))?;
        Some(shared.workspace.branch(self.win)?.seat())
    }

    /// Points the window's panel at the worktree it selects, if it has one, and its panel as it
    /// was left: made now if it's open and isn't, and told how its setup stands
    /// (`follow_environment`). Runs after each change to the shell.
    pub(crate) fn follow_environment_panel(&mut self, cx: &mut Context<Self>) {
        let selected = self.environment_selected(cx);
        self.right_panel.selected.clone_from(&selected);
        if let Some(seat) = selected {
            self.shared.update(cx, |shared, cx| {
                let open = shared.environments.open.contains(&seat);
                shared.follow_environment(&seat, open, cx);
            });
        }
    }

    /// Whether the panel of the worktree the window selects is open and has a place in the
    /// window: not beside the Settings tab, a pinned or a loose page, which are no worktree's.
    pub(crate) fn environment_panel_open(&self, cx: &App) -> bool {
        let shared = self.shared.read(cx);
        shared.workspace.checkout_shown(self.win) && self.right_panel.shows(&shared.environments)
    }

    /// Opens or closes the panel of the worktree at `seat`. Opened, the person is in it; closed
    /// while they were, they're in the tab shown again, which has the keyboard back.
    pub(crate) fn set_environment_open(&mut self, seat: Seat, open: bool, cx: &mut Context<Self>) {
        let was_in = self.in_panel(cx);
        self.shared.update(cx, |shared, cx| {
            let panels = &mut shared.environments;
            if open {
                panels.open.insert(seat);
            } else {
                panels.open.remove(&seat);
            }
            cx.notify();
        });
        self.right_panel.entered = open;
        if was_in && !open {
            self.keys_to_shown_tab(cx);
        }
        cx.notify();
    }

    /// Opens or closes the panel of the worktree the window selects, if it has one, as
    /// `layout_set` asks; the Settings tab and a pinned or a loose page, which the panel isn't
    /// drawn beside, are left for the worktree's tab when it opens.
    pub(crate) fn set_environment_panel_open(&mut self, open: bool, cx: &mut Context<Self>) {
        let by = self.win;
        let Some(seat) = self.environment_selected(cx) else {
            return;
        };
        if open {
            (self.shared).update(cx, |shared, _| shared.workspace.leave_apart_for(by));
        }
        self.set_environment_open(seat, open, cx);
    }

    /// What the panel's button and its action do: on the worktree at `at`, as
    /// `(project, branch)`, selected, closes its panel if it's shown and opens it otherwise; on
    /// another, opens its panel and the window selects it.
    pub(crate) fn toggle_environment_in(
        &mut self,
        (project, branch): (usize, usize),
        cx: &mut Context<Self>,
    ) {
        let shared = self.shared.read(cx);
        if !shared.has_environment((project, branch)) {
            return;
        }
        let seat = shared.workspace.projects[project].branches[branch].seat();
        if self.right_panel.selected.as_ref() == Some(&seat) {
            let open = !self.environment_panel_open(cx);
            self.set_environment_panel_open(open, cx);
        } else {
            self.set_environment_open(seat, true, cx);
            let by = self.win;
            self.shared.update(cx, |shared, cx| {
                shared.workspace.select_branch(by, project, branch);
                cx.notify();
            });
        }
    }

    /// Opens the Environment panel of the worktree at `seat`, as Set Up Environment does once
    /// it's made.
    pub(crate) fn show_environment(&mut self, seat: Seat, cx: &mut Context<Self>) {
        self.set_environment_open(seat, true, cx);
    }

    /// What the window does with the panel's action and its edge's drag.
    pub(crate) fn handle_environment(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ToggleEnvironment, _, cx| {
            let selected = this.shared.read(cx).workspace.selected_checkout(this.win);
            if let Some(at) = selected {
                this.toggle_environment_in(at, cx);
            }
        }))
        .on_drag_move(cx.listener(Self::resize_environment))
    }

    fn resize_environment(
        &mut self,
        event: &DragMoveEvent<EnvironmentResize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panels = &mut self.right_panel;
        let right = window.viewport_size().width.as_f32() - theme::GUTTER - panels.right_of;
        let width = (right - event.event.position.x.as_f32()).min(panels.widest);
        if panels.dragged != Some(width) {
            panels.dragged = Some(width);
            cx.notify();
        }
    }
}

mod button;
pub(crate) mod environment;
#[cfg(test)]
mod tests;
