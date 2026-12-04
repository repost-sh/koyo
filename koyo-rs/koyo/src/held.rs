//! The bar at the bottom of a pane the person and an agent both want (a browser page, the
//! agent desktop): who has it, and the person's one thing to do about it, in a floating
//! pill.

use gpui_kit::{
    AnyElement, App, ClickEvent, Div, FontWeight, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
    deferred, div, px,
};

use crate::theme::{self, Palette};

/// What the bar's button does.
pub type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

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

/// The bar, over the bottom of the pane it's a child of.
pub fn bar(held: Held, cx: &App) -> AnyElement {
    let p = theme::palette(cx);
    let button = button(held.id, held.label, p).on_click(held.on_click);
    let pill = div()
        .relative()
        .flex()
        .items_center()
        .gap_2()
        .max_w(px(WIDTH))
        .pl_3()
        .pr(px(5.))
        .py(px(5.))
        .rounded_full()
        .occlude()
        .text_xs()
        .text_color(p.text);
    let pill = theme::card::floating(pill, p);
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

/// The bar's button, and a notice's: a raised fill.
pub fn button(id: &'static str, label: &'static str, p: Palette) -> gpui_kit::Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py(px(3.))
        .rounded_full()
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .bg(p.raised)
        .hover(move |button| button.bg(p.hover))
        .child(label)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}
