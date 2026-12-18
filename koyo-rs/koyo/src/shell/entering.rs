//! Where the person is (`docs/layout.md`, Headers): the pane of the tab shown they're in, or the
//! Environment panel beside the panes (`crate::right_panel`). A press puts them where it lands,
//! and so does the pointer coming over a pane or the panel with no button down while focus
//! follows the mouse (Settings › General), with the keyboard in a pane; the panel takes no key.
//! Where they are has its hairline brighter; the panel is dimmed while they aren't in it, and
//! every other pane is faded where they have that on (Settings › Appearance, Fade inactive tabs).

use gpui_kit::{
    App, Bounds, Context, DispatchPhase, IntoElement, MouseDownEvent, MouseMoveEvent, Pixels,
    Styled as _, Window, canvas,
};

use super::Shell;
use crate::keyboard::Intent;
use crate::settings;

/// Where the person can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Over {
    /// The pane of the tab shown with this id.
    Pane(u64),
    /// The Environment panel.
    Panel,
}

impl Shell {
    /// Whether the person is `over` there.
    pub(super) fn is_in(&self, over: Over, cx: &App) -> bool {
        match over {
            Over::Pane(id) => !self.in_panel(cx) && self.shared.read(cx).is_current(self.win, id),
            Over::Panel => self.in_panel(cx),
        }
    }

    /// Whether the person is in the Environment panel beside the panes.
    pub(crate) fn in_panel(&self, cx: &App) -> bool {
        self.environment_panel_open(cx) && self.right_panel.entered()
    }

    /// A press landed `over` there: the person is in it from now on.
    fn pressed_in(&mut self, over: Over, cx: &mut Context<Self>) {
        match over {
            Over::Pane(id) => self.enter_pane(id, cx),
            Over::Panel => {
                if self.right_panel.enter() {
                    cx.notify();
                }
            }
        }
    }

    /// The pointer came `over` there with focus following the mouse: the person is in it from
    /// now on, with the keyboard in a pane, unless they already were.
    fn pointer_over(&mut self, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_in(over, cx) {
            return;
        }
        match over {
            Over::Pane(id) => {
                self.focus_pane(id, Intent::PaneFocus, window, cx);
            }
            Over::Panel => {
                self.right_panel.enter();
                cx.notify();
            }
        }
    }
}

/// Hears a press anywhere `over` a pane or the panel, which puts the person in it: on its way
/// down, and by where it is rather than by what's under the pointer, as much of what's drawn
/// keeps presses from what's behind it (a chat's composer, a page's notice). While focus follows
/// the mouse, the pointer moving over it with no button down puts the person in it too, heard
/// the same way: a native view, as a page is, keeps the moves over it from GPUI's own content
/// on their way up.
pub(super) fn hears_the_pointer(over: Over, cx: &Context<Shell>) -> impl IntoElement + use<> {
    let shell = cx.weak_entity();
    let follows = settings::get(cx).focus_follows_mouse;
    let hear = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let pressed = shell.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && bounds.contains(&event.position) {
                (pressed.update(cx, |shell, cx| shell.pressed_in(over, cx))).ok();
            }
        });
        if follows {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                let here = bounds.contains(&event.position) && event.pressed_button.is_none();
                if phase == DispatchPhase::Capture && here {
                    (shell.update(cx, |shell, cx| shell.pointer_over(over, window, cx))).ok();
                }
            });
        }
    };
    canvas(|_, _, _| (), hear).absolute().top_0().left_0().size_full()
}

#[cfg(test)]
mod tests;
