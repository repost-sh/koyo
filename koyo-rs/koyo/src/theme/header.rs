//! The header over each pane of the tab shown (`docs/layout.md`, Headers). Its icon and title at
//! its left, its buttons at its right, each round, lit under the pointer and in the accent while
//! what it opens is shown, its tooltip saying what it does and the key that does it too.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, Context, Div, ElementId, Empty, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};

use super::Palette;

/// How tall a header is.
pub const HEIGHT: f32 = 32.;
/// How big a button is across, and the glyph in it.
const BUTTON: f32 = 22.;
const GLYPH: f32 = 13.;
/// How big the icon before the title is.
pub const TITLE_ICON: f32 = 13.;
/// How far the accent tints a lit button.
const LIT: f32 = 0.16;

/// A header, as yet without its title or its buttons.
pub fn bar(p: Palette) -> Div {
    div()
        .h(px(HEIGHT))
        .flex_shrink_0()
        .pl_2p5()
        .pr_1p5()
        .flex()
        .items_center()
        .gap_1()
        .border_b_1()
        .border_color(p.hairline)
        .text_xs()
        .text_color(p.muted)
}

/// The header's left: `icon`, then `title`, cut short to fit, as wide as the header leaves it.
pub fn title(icon: impl IntoElement, title: Div, p: Palette) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2()
        .child(icon)
        .child(title.min_w_0().text_color(p.text))
}

/// A round button showing `glyph`, lit under the pointer, in the accent while `lit`. Pressed, it
/// takes up nothing under it: a pane's header, dragged, moves the pane.
pub fn button(id: impl Into<ElementId>, glyph: IconName, lit: bool, p: Palette) -> Stateful<Div> {
    frame(id, lit, p).child(Icon::new(glyph).size(px(GLYPH)))
}

/// What a button is drawn in, round and lit as `button` says, without what it shows.
pub fn frame(id: impl Into<ElementId>, lit: bool, p: Palette) -> Stateful<Div> {
    crate::button::bare(id)
        .relative()
        .size(px(BUTTON))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .map(|button| {
            if lit {
                button.bg(p.accent.opacity(LIT)).text_color(p.accent)
            } else {
                button
                    .text_color(p.muted)
                    .hover(move |button| button.bg(p.hover).text_color(p.text))
            }
        })
}

/// `button` with a tooltip saying `says`, and the key `key` is bound to when it's given.
pub fn tip(
    button: Stateful<Div>,
    says: impl Into<SharedString>,
    key: Option<Box<dyn Action>>,
) -> Stateful<Div> {
    tip_in(button, says, key, None)
}

/// [`tip`], the key the one `key` is bound to in the key context `context`, where it's bound
/// only there: a terminal's keys are its own.
pub fn tip_in(
    button: Stateful<Div>,
    says: impl Into<SharedString>,
    key: Option<Box<dyn Action>>,
    context: Option<&'static str>,
) -> Stateful<Div> {
    let says = says.into();
    button.tooltip(move |window, cx| {
        let tip = Tooltip::new(says.clone());
        match key.as_deref() {
            Some(key) => tip.action(key, context),
            None => tip,
        }
        .build(window, cx)
    })
}

/// What a pane's content adds to its header, drawn by reaching into the content's view `V`: it's
/// built again as that view changes, and the shell, which draws the header, isn't.
pub struct Part<V: 'static> {
    of: WeakEntity<V>,
    draw: fn(&mut V, &mut Window, &mut Context<V>) -> AnyElement,
}

impl<V: 'static> Part<V> {
    /// The part of `of` that `draw` draws.
    pub fn new(of: WeakEntity<V>, draw: fn(&mut V, &mut Window, &mut Context<V>) -> AnyElement) -> Self {
        Part { of, draw }
    }
}

impl<V: 'static> Render for Part<V> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let draw = self.draw;
        let drawn = self.of.update(cx, |view, cx| draw(view, window, cx));
        div()
            .size_full()
            .min_w_0()
            .flex()
            .items_center()
            .child(drawn.unwrap_or_else(|_| Empty.into_any_element()))
    }
}
