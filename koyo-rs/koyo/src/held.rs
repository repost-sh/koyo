//! The bar at the bottom of a pane the person and an agent both want (a browser page, the
//! agent desktop): who has it, and the person's one thing to do about it, in a floating
//! pill.

use gpui_kit::{
    AnyElement, ClickEvent, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
    deferred, div, px,
};

use crate::theme::card::HAIRLINE;

/// What the bar's button does.
pub type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>;

/// What the bar says, and the button beside it: its id, its label and what it does.
pub struct Held {
    pub text: String,
    pub id: &'static str,
    pub label: &'static str,
    pub on_click: OnClick,
}

/// How wide the bar is at most, how far up from the pane's foot it sits, and about how high
/// it is.
const WIDTH: f32 = 560.;
const BOTTOM: f32 = 14.;
const HEIGHT: f32 = 34.;
/// The room the bar takes at its pane's foot, a gap above it included: what a pane keeps
/// clear when the bar must cover nothing of it.
pub const ROOM: f32 = BOTTOM + HEIGHT + 8.;

/// The pill's colours, the same in either appearance and whatever the theme: black, solid,
/// with white text and a thin grey line round it, and its button a lighter grey that lightens
/// under the pointer. It lies over a page of any colour, which is a native view the renderer
/// can't see under it, so a see-through card had nothing to show through it there: the pill
/// came up with no fill at times (the owner, 2026-12-06: always black, white text, a thin
/// grey border). The line is half see-through: solid, it was too bright (the owner, the
/// same day).
const FILL: Hsla = grey(0.);
const TEXT: Hsla = grey(1.);
const EDGE: Hsla = Hsla {
    a: 0.5,
    ..grey(0.4)
};
const BUTTON: (Hsla, Hsla) = (grey(0.2), grey(0.3));

/// A solid grey, as light as `l`.
const fn grey(l: f32) -> Hsla {
    Hsla {
        h: 0.,
        s: 0.,
        l,
        a: 1.,
    }
}

/// The bar, over the bottom of the pane it's a child of.
pub fn bar(held: Held) -> AnyElement {
    let button = button(held.id, held.label, BUTTON).on_click(held.on_click);
    let pill = div()
        .flex()
        .items_center()
        .gap_2()
        .max_w(px(WIDTH))
        .pl_3()
        .pr(px(5.))
        .py(px(5.))
        .occlude()
        .rounded_full()
        .bg(FILL)
        .border(px(HAIRLINE))
        .border_color(EDGE)
        .shadow_md()
        .text_xs()
        .text_color(TEXT);
    let bar = div()
        .absolute()
        .bottom(px(BOTTOM))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(pill.child(div().truncate().child(held.text)).child(button));
    deferred(bar).into_any_element()
}

/// The bar's button, and a notice's: filled in the first of `fills`, in the second under the
/// pointer.
pub fn button(
    id: &'static str,
    label: &'static str,
    (fill, hover): (Hsla, Hsla),
) -> gpui_kit::Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py(px(3.))
        .rounded_full()
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .bg(fill)
        .hover(move |button| button.bg(hover))
        .child(label)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

#[cfg(test)]
mod tests;
