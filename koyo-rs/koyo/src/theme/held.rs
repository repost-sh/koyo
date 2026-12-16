//! The pill at the bottom of a pane the person and an agent both want (a browser page, the
//! agent desktop, a simulator, a terminal): Watching, with Take control, while an agent has it;
//! You're in control, with Stop, once the person took it; and for a device of the person's own
//! lent to agents, Take it back.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{
    AnyElement, ClickEvent, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
    deferred, div, px,
};

use crate::cut::Cut;

use super::card::HAIRLINE;
use super::gray;

/// What the pill's button does.
pub type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>;

/// Who has the pane, as the pill says it.
pub enum Said {
    /// An agent: Watching, and Take control.
    Watching,
    /// The person, who took it from an agent: You're in control, and Stop, which gives it back.
    InControl,
    /// A device of the person's own, lent to `whom`: Watching while an agent `used` it, else
    /// that it's lent; and Take it back, which ends the lending.
    Lent { whom: String, used: bool },
    /// A mobile device of the person's own leads the terminal's size: shows the device name and
    /// Take control, which resizes the terminal back to this window's pane.
    Mobile { name: String },
}

/// The pill: what it says, its button's id and what that does.
pub struct Held {
    pub said: Said,
    pub id: &'static str,
    pub on_click: OnClick,
}

/// How wide the pill is at most, how far up from the pane's foot it sits, and how high it is.
const WIDTH: f32 = 560.;
const BOTTOM: f32 = 14.;
const HEIGHT: f32 = 42.;
/// The room the pill takes at its pane's foot, a gap above it included: what a pane keeps
/// clear when the pill must cover nothing of it.
pub const ROOM: f32 = BOTTOM + HEIGHT + 8.;

/// The pill's colours, the same in either appearance and whatever the theme, as the owner
/// drew it (2026-12-07): a near-black grey with a slightly lighter line round it; Watching
/// in grey beside a white Take control; You're in control in white beside a Stop a shade
/// lighter than the pill. It lies over a page of any colour, a native view the renderer can't
/// see under, so it's solid.
const FILL: Hsla = gray(0.12, 1.);
const EDGE: Hsla = gray(0.19, 1.);
const TEXT: Hsla = gray(0.96, 1.);
const MUTED: Hsla = gray(0.67, 1.);
/// A button's fill, its fill under the pointer and its text: the one the person takes with,
/// and Stop.
const TAKE: (Hsla, Hsla, Hsla) = (gray(0.96, 1.), gray(0.86, 1.), gray(0.07, 1.));
const STOP: (Hsla, Hsla, Hsla) = (gray(0.16, 1.), gray(0.22, 1.), TEXT);

/// What the pill shows for `said`: its icon, its words and their colour, and its button's
/// label and colours.
fn face(said: Said) -> (Option<IconName>, String, Hsla, &'static str, (Hsla, Hsla, Hsla)) {
    match said {
        Said::Watching => (Some(IconName::Eye), "Watching".into(), MUTED, "Take control", TAKE),
        Said::InControl => (
            Some(IconName::SquareMousePointer),
            "You're in control".into(),
            TEXT,
            "Stop",
            STOP,
        ),
        Said::Lent { used: true, .. } => {
            (Some(IconName::Eye), "Watching".into(), MUTED, "Take it back", TAKE)
        }
        Said::Lent { whom, used: false } => {
            (None, format!("Lent to {whom}"), MUTED, "Take it back", TAKE)
        }
        Said::Mobile { name } => (
            Some(IconName::Smartphone),
            format!("Controlled on {name}"),
            MUTED,
            "Take control",
            TAKE,
        ),
    }
}

/// The pill, over the bottom of the pane it's a child of.
pub fn bar(held: Held) -> AnyElement {
    let (glyph, words, color, label, (fill, hover, ink)) = face(held.said);
    let button = button(held.id, label, (fill, hover))
        .flex_shrink_0()
        .px_3()
        .py(px(5.))
        .text_color(ink)
        .on_click(held.on_click);
    let said = div()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2()
        .text_color(color)
        .children(glyph.map(|glyph| Icon::new(glyph).size(px(16.)).flex_shrink_0()))
        .child(div().cut().child(words));
    let pill = div()
        .h(px(HEIGHT))
        .flex()
        .items_center()
        .gap(px(10.))
        .max_w(px(WIDTH))
        .pl(px(14.))
        .pr(px(5.))
        .occlude()
        .rounded_full()
        .bg(FILL)
        .border(px(HAIRLINE))
        .border_color(EDGE)
        .shadow_md()
        .text_sm()
        .child(said)
        .child(button);
    let bar = div()
        .absolute()
        .bottom(px(BOTTOM))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(pill);
    deferred(bar).into_any_element()
}

/// The pill's button, and a notice's: filled in the first of `fills`, in the second under the
/// pointer.
pub fn button(
    id: &'static str,
    label: &'static str,
    (fill, hover): (Hsla, Hsla),
) -> gpui_kit::Stateful<Div> {
    crate::button::bare(id)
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
