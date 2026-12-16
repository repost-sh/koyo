//! What a terminal shows of its state: a dot on its tab; in its pane's header its status, who
//! watches, and Stop (Close once the program ended); and at its pane's foot, while an agent
//! holds it or the person took it from one, the pill with Take control or Stop (`held`). The
//! buttons ask the daemon straight away; what changes comes back as its events.

use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Hsla, InteractiveElement as _, ParentElement as _,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use koyo_term::{TermClient, ToggleResponsive};
use koyo_term_control::{Handle, Status};

use super::responsive::ResponsiveTerminal;
use super::states::{State, most_urgent, waits};
use crate::theme::held::{self, Held, OnClick, Said};
use crate::model::{Pane, Tab};
use crate::pane;
use crate::place::{HostId, Seat};
use crate::responsive::bar::toggle_button;
use crate::shell::{Shell, cut_to_fit};
use crate::theme::Palette;

impl Shell {
    /// The colour `tab`'s terminals are shown in, the most urgent of them, and whether it waits for
    /// the person; none while it has no terminal.
    pub fn tab_terminal_colour(&self, tab: &Tab, p: Palette) -> Option<(Hsla, bool)> {
        let status = most_urgent(self.tab_terminal_statuses(tab))?;
        Some((color(status, p), waits(status)))
    }

    /// Whether the shell draws `host`'s terminal `handle`, in a tab of the selected checkout: the
    /// tab shown is one of those, or a pinned or a loose page's, which holds only pages.
    pub(super) fn terminal_drawn(&self, host: HostId, handle: &Handle) -> bool {
        let Some(id) = self.terminals.tab_of(host, handle) else {
            return false;
        };
        (self.workspace.branch())
            .is_some_and(|unit| unit.tabs().iter().any(|tab| tab.shows_terminal(id)))
    }

    /// Whether a terminal of `tab` waits for the person.
    pub fn tab_terminal_waits(&self, tab: &Tab) -> bool {
        tab.any_pane(&|pane| self.pane_terminal_status(pane).is_some_and(waits))
    }

    /// What `tab`'s terminals are doing, those the daemon has told of.
    fn tab_terminal_statuses(&self, tab: &Tab) -> impl Iterator<Item = Status> {
        (tab.panes().into_iter()).filter_map(|pane| self.pane_terminal_status(pane))
    }

    /// What the terminal `pane` shows is doing, while it shows one the daemon has told of. A
    /// chat's CLI says what it's doing itself (`Shell::cli_chat_activity`): the daemon can only
    /// guess at a full-screen program's.
    fn pane_terminal_status(&self, pane: &Pane) -> Option<Status> {
        Some(self.terminal_state(pane.shell()?)?.status)
    }

    /// Whether the daemon runs terminal `id`, and its program hasn't ended.
    pub(crate) fn terminal_runs(&self, id: u64) -> bool {
        (self.terminal_state(id)).is_some_and(|state| state.status != Status::Exited)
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

    fn terminal_state(&self, id: u64) -> Option<&State> {
        self.terminals.state_of(id)
    }

    /// What terminal pane `id`'s header shows of its terminal, once it's known.
    pub(crate) fn terminal_bar(
        &self,
        id: u64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let state = self.terminal_state(id)?;
        let key = usize::try_from(id).unwrap_or(usize::MAX);
        let observers = state.control.observers.len();
        Some(
            div()
                .id(("terminal-bar", key))
                .size_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .overflow_hidden()
                .child(dot(state.status, p))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(p.text)
                        .child(words(state.status)),
                )
                .when(!state.reason.is_empty(), |bar| {
                    bar.child(cut_to_fit(state.reason.clone()))
                })
                .child(div().flex_1())
                .when(observers > 0, |bar| {
                    bar.child(cut_to_fit(format!("watching: {observers}")))
                })
                .children(self.responsive_toggle(id, key, cx))
                .child(
                    crate::button::bare(("terminal-activity", key))
                        .flex_shrink_0()
                        .px_1p5()
                        .rounded(px(4.))
                        .text_color(p.text)
                        .cursor_pointer()
                        .when(self.terminals.panels.contains_key(&id), |toggle| {
                            toggle.bg(p.selected)
                        })
                        .hover(|style| style.bg(p.hover))
                        .tooltip(|window, cx| Tooltip::new("Activity  ⌘⇧L").build(window, cx))
                        .child("Activity")
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_activity(id, cx))),
                )
                .child(stop_button(id, key, state.status == Status::Exited, p, cx)),
        )
    }
}

impl Shell {
    /// The pill at the foot of terminal pane `id`: Watching, with Take control, while an agent
    /// holds its terminal; You're in control, with Stop, which opens it to agents again, once
    /// the person took it; or Controlled on the phone's name, with Take control, while a phone
    /// leads the terminal's size.
    pub(super) fn terminal_held(&self, id: u64) -> Option<AnyElement> {
        let (host, handle) = self.terminals.terminal_of(id)?;
        let handle = handle.clone();
        let state = self.terminal_state(id)?;
        if state.agent().is_some() || state.yours() {
            let client = self.terminals.client(&host)?;
            let (said, button_id, take) = if state.agent().is_some() {
                (Said::Watching, "terminal-take-control", true)
            } else {
                (Said::InControl, "terminal-give-back", false)
            };
            let on_click: OnClick = Box::new(move |_, _, cx| control(&client, &handle, take, cx));
            return Some(held::bar(Held {
                said,
                id: button_id,
                on_click,
            }));
        }
        let mobile = state.mobile_lead()?;
        let view = self.terminals.view(id)?;
        let on_click: OnClick = Box::new(move |_, _, cx| {
            view.update(cx, |view, _| view.take_lead());
        });
        Some(held::bar(Held {
            said: Said::Mobile {
                name: mobile.label.clone(),
            },
            id: "terminal-take-lead",
            on_click,
        }))
    }

    /// The toggle of responsive mode (`docs/responsive.md` 3.3), the browser toolbar's: pins
    /// the terminal at what the pane holds, or lets it fill the pane again; selected while
    /// it's pinned.
    fn responsive_toggle(&self, id: u64, key: usize, cx: &App) -> Option<Button> {
        let made = self.terminals.views.get(&id)?;
        let responsive = made.responsive.clone();
        let pinned = made.pinned;
        Some(
            toggle_button(
                ("terminal-responsive", key),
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

/// Stop, which ends the program and closes the terminal; Close once the program ended.
fn stop_button(
    id: u64,
    key: usize,
    exited: bool,
    p: Palette,
    cx: &mut Context<Shell>,
) -> Stateful<Div> {
    crate::button::bare(("terminal-stop", key))
        .flex_shrink_0()
        .px_1p5()
        .rounded(px(4.))
        .text_color(p.text)
        .cursor_pointer()
        .hover(|style| style.bg(p.hover))
        .active(|style| style.bg(p.selected))
        .tooltip(|window, cx| {
            Tooltip::new("End its program and close the terminal").build(window, cx)
        })
        .child(if exited { "Close" } else { "Stop" })
        .on_click(cx.listener(move |this, _, window, cx| {
            this.stop_terminal(id, window, cx);
        }))
}

/// Takes control of `handle` for the person, or gives it back.
fn control(client: &Arc<TermClient>, handle: &Handle, take: bool, cx: &mut App) {
    let (client, handle) = (Arc::clone(client), handle.clone());
    cx.background_spawn(async move {
        let done = client.connection_now().and_then(|session| {
            if take {
                session.claim(&handle, false, None)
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
        Status::Idle | Status::Unknown => p.muted.opacity(0.6),
    }
}

pub(super) fn words(status: Status) -> SharedString {
    status.words().into()
}
