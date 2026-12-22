//! The composer's card (`docs/chat.md` 5.3): what's asked, held, attached and typed, and the
//! footer, on a pane of Liquid Glass as the phone's composer is (`shell/glass.rs`), its chips on
//! capsules of glass of their own; or, with no glass, on a card GPUI draws
//! (`theme::card::floating`).

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::Textarea;
use gpui_kit::{
    Context, Div, Focusable as _, InteractiveElement as _, MouseButton, ParentElement as _,
    Styled as _, Window, div, px,
};

use super::{ChatComposer, RADIUS};
use crate::shell::glass;
use crate::theme::fonts::at_chat_size;
use crate::theme::{self, Palette};

impl ChatComposer {
    /// The card, with what's `typed`, telling the composer's edge where it's laid out.
    pub(super) fn card(&self, typed: &str, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let surface = div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .pt_3()
            .pb_2()
            .px_3()
            .rounded(px(RADIUS))
            .debug_selector(|| "chat-composer".to_owned())
            .children(crate::marks::mark("chat-composer"))
            .occlude();
        let pane = glass::Pane::new("chat-composer-glass", RADIUS, window, cx);
        let surface = if pane.on_glass() {
            surface
        } else {
            theme::card::floating(surface, p)
        };
        let surface = Self::takes_drops(surface, p, cx)
            .children(self.drawer(typed, p, cx))
            .children(self.held_queue(p, cx))
            .children(self.tiles(p, cx))
            .child(at_chat_size(
                Textarea::new(&self.text)
                    .appearance(false)
                    .on_paste(self.takes_paste(cx)),
                cx,
            ))
            .child(self.footer(typed, &pane, p, cx))
            .children(self.suggestions(p, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus_handle(cx), cx)),
            );
        let placement = self.placement.clone();
        pane.under(surface, cx)
            .w_full()
            .on_prepaint(move |bounds, _, _| placement.card_at(bounds))
    }
}
