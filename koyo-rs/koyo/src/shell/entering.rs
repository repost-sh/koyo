//! Where the person is (`docs/layout.md`, Headers): the pane of the tab shown they're in. A press
//! puts them where it lands, and so does the pointer coming over a pane with no button down
//! while focus follows the mouse (Settings › General), with the keyboard. The pane they're in
//! has its hairline brighter; every other pane is faded where they have that on (Settings ›
//! Appearance, Fade inactive tabs).

use gpui_kit::{
    App, Bounds, Context, DispatchPhase, IntoElement, MouseDownEvent, MouseMoveEvent, Pixels,
    Styled as _, Window, canvas,
};

use super::Shell;
use crate::keyboard::Intent;
use crate::settings;

impl Shell {
    /// The pointer came over pane `id` with focus following the mouse: the person is in it from
    /// now on, with the keyboard, unless they already were.
    fn pointer_over(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shared.read(cx).is_current(self.win, id) {
            self.focus_pane(id, Intent::PaneFocus, window, cx);
        }
    }
}

/// Hears a press anywhere over pane `id`, which puts the person in it: on its way down, and by
/// where it is rather than by what's under the pointer, as much of what's drawn keeps presses
/// from what's behind it (a chat's composer, a page's notice). While focus follows the mouse,
/// the pointer moving over it with no button down puts the person in it too, heard the same
/// way: a native view, as a page is, keeps the moves over it from GPUI's own content on their
/// way up.
pub(super) fn hears_the_pointer(id: u64, cx: &Context<Shell>) -> impl IntoElement + use<> {
    let shell = cx.weak_entity();
    let follows = settings::get(cx).focus_follows_mouse;
    let hear = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let pressed = shell.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && bounds.contains(&event.position) {
                (pressed.update(cx, |shell, cx| shell.enter_pane(id, cx))).ok();
            }
        });
        if follows {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                let here = bounds.contains(&event.position) && event.pressed_button.is_none();
                if phase == DispatchPhase::Capture && here {
                    (shell.update(cx, |shell, cx| shell.pointer_over(id, window, cx))).ok();
                }
            });
        }
    };
    canvas(|_, _, _| (), hear).absolute().top_0().left_0().size_full()
}

#[cfg(test)]
mod tests;
