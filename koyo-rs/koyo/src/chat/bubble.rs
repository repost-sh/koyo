//! The bubble a message is said in (`docs/chat.md` 5.3), the person's on the right and the agent's on
//! the left: its shape, the tail that points at who said it, and when it was said, beside a
//! paragraph's end where both fit and under anything longer.

use gpui_kit::component::text::TextView;
use gpui_kit::{
    Bounds, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, PathBuilder, Pixels, Styled as _, Window,
    canvas, div, point, px, relative,
};
use koyo_agent::ids::Time;
use koyo_agent::words::{clock, unread_line};

use crate::theme::Palette;

/// How round a message's corners are.
const RADIUS: f32 = 16.;
/// How far out of its bubble a tail reaches, how far up the bubble's side it starts, and how far in
/// from that side it meets the bubble's foot.
const TAIL: f32 = 6.;
const TAIL_UP: f32 = 8.;
const TAIL_IN: f32 = 7.;

/// Who said a message, which is the side its bubble is on.
#[derive(Clone, Copy)]
pub(super) enum Speaker {
    Person,
    Agent,
}

/// A message's shape, filled or dashed as its row says.
pub(super) fn bubble() -> Div {
    div()
        .max_w(relative(0.8))
        .px(px(14.))
        .py(px(9.))
        .rounded(px(RADIUS))
}

/// The bubble of what's been said, filled with `fill`, solid, with the tail of who it `points` at.
pub(super) fn said(fill: Hsla, points: Option<Speaker>) -> Div {
    let tail = points.map(|speaker| {
        canvas(|_, _, _| (), move |bounds, (), window, _| tail(bounds, speaker, fill, window))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    });
    bubble().relative().bg(fill).children(tail)
}

/// Fills the corner at the foot of the bubble at `bounds`, on the side of `speaker`, out to a point.
fn tail(bounds: Bounds<Pixels>, speaker: Speaker, fill: Hsla, window: &mut Window) {
    let (side, out) = match speaker {
        Speaker::Person => (bounds.right(), 1.),
        Speaker::Agent => (bounds.left(), -1.),
    };
    let at = |outward: f32, up: f32| point(side + px(outward * out), bounds.bottom() - px(up));
    let across = RADIUS - TAIL_IN;
    let foot = RADIUS - (RADIUS * RADIUS - across * across).sqrt();
    let mut path = PathBuilder::fill();
    path.move_to(at(0., RADIUS));
    path.line_to(at(0., TAIL_UP));
    path.curve_to(at(TAIL, 0.), at(0., 1.5));
    path.curve_to(at(-TAIL_IN, foot), at(-2., 0.));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, fill);
    }
}

/// Whether `text` says no more than a paragraph: a list, a table or code takes lines of its own, and
/// when it was said goes under them.
pub(super) fn is_a_paragraph(text: &str) -> bool {
    !text.trim().contains('\n')
}

/// `words`, a paragraph, with the `time` they were said: beside their end where both fit in the
/// bubble, else under them, at its right.
pub(super) fn timed(words: impl IntoElement, time: Option<impl IntoElement>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_end()
        .gap_x(px(10.))
        .child(
            div()
                .debug_selector(|| "chat-words".into())
                .min_w_0()
                .max_w_full()
                .child(words),
        )
        .children(time.map(|time| div().flex_none().ml_auto().child(time)))
}

/// The `time` a message was said, on a line of its own under the rest, at the right of its bubble.
pub(super) fn under(time: impl IntoElement) -> Div {
    div().flex().justify_end().child(time)
}

/// When a message was said; none for one from before that was kept.
pub(super) fn time(at: Option<&Time>, p: Palette) -> Option<Div> {
    let at = at.and_then(clock)?;
    Some(div().text_xs().text_color(p.muted).child(at))
}

/// The line over the first of `count` answers a person hasn't read.
pub(super) fn unread(count: usize, p: Palette) -> Div {
    div()
        .flex()
        .justify_center()
        .w_full()
        .py(px(5.))
        .rounded(px(8.))
        .bg(p.wash)
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .debug_selector(|| "chat-unread".into())
        .child(unread_line(count))
}

/// `text` with its links and quieter words in the colours of `p`, a bubble's
/// ([`Palette::in_bubble`]).
pub(super) fn in_bubble(text: TextView, p: Palette) -> TextView {
    text.link_color(p.accent).muted_color(p.muted)
}
