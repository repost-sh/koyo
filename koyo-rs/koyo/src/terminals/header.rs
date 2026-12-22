//! What a terminal shows of its state: a dot on its tab and on its row in its group's list; in
//! its pane's header the responsive toggle and the button of its activity panel; and at its pane's foot, while an agent holds
//! it or the person took it from one, the pill with Take control or Stop (`held`). The buttons
//! ask the daemon straight away; what changes comes back as its events.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, Hsla, ParentElement as _,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, div,
};
use koyo_term::{TermClient, ToggleResponsive};
use koyo_term_control::{Controller, Handle, Status, TerminalRecord};

use super::beside::ToggleActivity;
use super::responsive::ResponsiveTerminal;
use super::states::{most_urgent, waits};
use crate::model::{NewPane, Pane, Tab, TermRef};
use crate::pane;
use crate::place::Seat;
use crate::responsive::bar::toggle_button;
use crate::shell::{NewTerminal, Shared, Shell};
use crate::theme::held::{self, Held, OnClick, Said};
use crate::theme::{Palette, header};

impl Shell {
    /// What the header shows of `terminal`, once its daemon has said of it: in its terminal
    /// group's (`grouped`), New Terminal, which opens another in the group; the responsive toggle
    /// and the activity panel's button.
    pub(crate) fn terminal_bar(
        &self,
        terminal: &TermRef,
        grouped: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let shared = self.shared.read(cx);
        shared.terminal_state(terminal)?;
        let key = element_key(terminal);
        Some(
            div()
                .ml_auto()
                .flex()
                .items_center()
                .gap_2()
                .when(grouped, |bar| {
                    bar.child(self.new_terminal_button(&key, p, cx))
                })
                .children(shared.responsive_toggle(terminal, &key, cx))
                .child(self.activity_button(terminal, &key, p, cx)),
        )
    }

    /// New Terminal in a terminal group's header: another terminal in the group, shown, as the
    /// menu's New Terminal opens one.
    fn new_terminal_button(&self, key: &str, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let id = ElementId::Name(format!("terminal-group-new-{key}").into());
        let button =
            header::button(id, IconName::Plus, false, p).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.new_tab(NewPane::Terminal, cx);
            }));
        header::tip(button, "New Terminal", Some(Box::new(NewTerminal)))
    }

    /// The button that shows `terminal`'s activity panel beside it, or hides it: lit while it's
    /// shown.
    fn activity_button(
        &self,
        terminal: &TermRef,
        key: &str,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let shown = self.shared.read(cx).terminals.panels.contains_key(terminal);
        let id = ElementId::Name(format!("terminal-activity-{key}").into());
        let toggled = terminal.clone();
        let button = header::button(id, IconName::RotateCcwClock, shown, p).on_click(cx.listener(
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.shared
                    .update(cx, |shared, cx| shared.toggle_activity(&toggled, cx));
            },
        ));
        header::tip_in(
            button,
            "Activity",
            Some(Box::new(ToggleActivity)),
            Some(koyo_term::CONTEXT),
        )
    }
}

/// What tells `terminal` apart from every other terminal among the elements of a window: its
/// host and its handle.
pub(crate) fn element_key(terminal: &TermRef) -> String {
    format!("{:?}-{}", terminal.host, terminal.handle)
}

impl Shared {
    /// The colour `tab`'s terminals are shown in, the most urgent of them, and whether it waits for
    /// the person; none while it has no terminal.
    pub fn tab_terminal_colour(&self, tab: &Tab, p: Palette) -> Option<(Hsla, bool)> {
        let status = most_urgent(self.tab_terminal_statuses(tab))?;
        Some((color(status, p), waits(status)))
    }

    /// Whether a window open draws what `terminal` is doing: a tab of the checkout it selected
    /// holds it, which the tab's dot shows, and its row in its terminal group's list too, the
    /// terminal shown in the group or not.
    pub(super) fn terminal_drawn(&self, terminal: &TermRef) -> bool {
        (self.open_windows()).any(|by| {
            (self.workspace.branch(by))
                .is_some_and(|unit| unit.tabs().iter().any(|tab| tab.holds_terminal(terminal)))
        })
    }

    /// Whether a terminal of `tab` waits for the person.
    pub fn tab_terminal_waits(&self, tab: &Tab) -> bool {
        self.tab_terminal_statuses(tab).any(waits)
    }

    /// What `tab`'s terminals are doing, those the daemon has told of.
    fn tab_terminal_statuses<'a>(&'a self, tab: &'a Tab) -> impl Iterator<Item = Status> + 'a {
        (tab.panes().into_iter()).flat_map(|pane| self.pane_terminal_statuses(pane))
    }

    /// What the terminals `pane` holds are doing, those the daemon has told of: a terminal's,
    /// or each of a terminal group's. A chat's CLI says what it's doing itself
    /// (`Shared::cli_chat_activity`): the daemon can only guess at a full-screen program's.
    pub(crate) fn pane_terminal_statuses<'a>(
        &'a self,
        pane: &'a Pane,
    ) -> impl Iterator<Item = Status> + 'a {
        (pane.shells()).filter_map(|terminal| Some(self.terminal_state(terminal)?.status))
    }

    /// Whether its daemon runs `terminal`, and its program hasn't ended.
    pub(crate) fn terminal_runs(&self, terminal: &TermRef) -> bool {
        (self.terminal_state(terminal)).is_some_and(|state| state.status != Status::Exited)
    }

    /// How many terminals the checkout `worktree`'s host keeps for it, its chats' aside.
    pub fn terminal_count(&self, worktree: &Seat) -> usize {
        (self.terminals.states(&worktree.host)).map_or(0, |states| states.count_in(&worktree.path))
    }

    /// How many terminals of the checkout `worktree`, on its host, wait for the person.
    pub fn terminals_needing_input(&self, worktree: &Seat) -> usize {
        (self.terminals.states(&worktree.host))
            .map_or(0, |states| states.needing_input(&worktree.path))
    }

    /// Whether the checkout `worktree`'s host keeps terminals for it.
    pub fn has_terminals(&self, worktree: &Seat) -> bool {
        self.terminal_count(worktree) > 0
    }

    pub(super) fn terminal_state(&self, terminal: &TermRef) -> Option<&TerminalRecord> {
        self.terminals.state_of(terminal)
    }
}

impl Shared {
    /// The pill at the foot of `terminal`'s pane: Watching, with Take control, while an agent
    /// holds it; You're in control, with Stop, which opens it to agents again, once the person
    /// took it.
    pub(super) fn terminal_held(&self, terminal: &TermRef) -> Option<AnyElement> {
        let holder = self.terminal_state(terminal)?.control.holder.as_ref()?;
        let (said, button_id, take) = match holder {
            Controller::Agent { .. } => (Said::Watching, "terminal-take-control", true),
            Controller::Human { .. } => (Said::InControl, "terminal-give-back", false),
        };
        let handle = terminal.handle.clone();
        let client = self.terminals.client(&terminal.host)?;
        let on_click: OnClick = Box::new(move |_, _, cx| control(&client, &handle, take, cx));
        Some(held::bar(Held {
            said,
            id: button_id,
            on_click,
        }))
    }

    /// The toggle of responsive mode (`docs/responsive.md` 3.3), the browser toolbar's: pins
    /// the terminal at what the pane holds, or lets it fill the pane again; selected while
    /// it's pinned.
    fn responsive_toggle(&self, terminal: &TermRef, key: &str, cx: &App) -> Option<Button> {
        let made = self.terminals.views.get(terminal)?;
        let responsive = made.responsive.clone();
        let pinned = made.pinned;
        Some(
            toggle_button(
                ElementId::Name(format!("terminal-responsive-{key}").into()),
                pinned,
                &ToggleResponsive,
                koyo_term::CONTEXT,
                cx,
            )
            .on_click(move |_, _, cx: &mut App| {
                responsive.update(cx, ResponsiveTerminal::toggle);
            }),
        )
    }
}

/// Takes control of `handle` for the person, or gives it back.
fn control(client: &Arc<TermClient>, handle: &Handle, take: bool, cx: &mut App) {
    let (client, handle) = (Arc::clone(client), handle.clone());
    cx.background_spawn(async move {
        let done = client.connection_now().and_then(|session| {
            if take {
                session.claim(&handle)
            } else {
                session.release(&handle)
            }
        });
        if let Err(error) = done {
            log::warn!("the daemon refused: {error}");
        }
    })
    .detach();
}

/// The dot a status shows as.
pub fn dot(status: Status, p: Palette) -> Div {
    pane::dot(color(status, p))
}

fn color(status: Status, p: Palette) -> Hsla {
    match status {
        Status::Running => p.added,
        Status::NeedsInput => p.modified,
        Status::Exited => p.danger,
        Status::Prompt | Status::Quiet | Status::Unknown => p.muted.opacity(0.6),
    }
}

pub(super) fn words(status: Status) -> SharedString {
    status.words().into()
}
