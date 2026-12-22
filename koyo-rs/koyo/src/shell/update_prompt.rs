//! The update (`docs/updates.md` 1), drawn in one of two forms: a card at the foot of the
//! sidebar while it's open, as Arc has it, and a pill in the window's top row, beside the
//! downloads button, while it's closed. Either is there while a newer Koyo is offered, comes in
//! or waits staged, and after an install failed; gone while there's nothing to do. One click
//! takes what it offers.
//!
//! Both are drawn from one [`Prompt`] of what `updates::shown` says, and keep no state: the
//! shell draws again as the update moves ([`observe`]), up to once a percent of a download.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    Subscription, div, px,
};

use super::Shell;
use crate::ring::ring;
use crate::theme::{self, Palette};
use crate::updates::{self, Shown};

/// How tall the pill is, as the top row's other buttons are.
const PILL: f32 = 22.;
/// The card's corners, the room round what's in it, and its button's height and corners.
const CARD_ROUNDED: f32 = 12.;
const CARD_PADDING: f32 = 8.;
const BUTTON: f32 = 30.;
const BUTTON_ROUNDED: f32 = 8.;
/// How big the ring is while the update is under way.
const RING: f32 = 14.;
/// How strong an offer's fill is under the pointer.
const PRESSABLE: f32 = 0.85;

/// What the update has to show, in either form: what it's about, all there is to say of it, and
/// what it does.
struct Prompt {
    title: &'static str,
    said: SharedString,
    does: Does,
}

/// What the update does while it's shown.
enum Does {
    /// One click, labelled `label`, takes what's offered, in `color`.
    Offer { label: &'static str, color: Hsla },
    /// It's under way, `percent` of the download come, none while it's checked, copied or handed
    /// over.
    Work { percent: Option<u8> },
}

impl Prompt {
    /// What `shown` has to show, in `p`'s colours; none while there's nothing to do.
    fn of(shown: Shown, p: Palette) -> Option<Prompt> {
        match shown {
            Shown::Quiet(_) => None,
            Shown::Offer { said, act, failed } => {
                let (title, color) = if failed {
                    ("Koyo Couldn't Update", p.danger)
                } else {
                    ("New Koyo Version Available", p.accent)
                };
                let does = Does::Offer { label: act, color };
                Some(Prompt { title, said, does })
            }
            Shown::Working { said, percent } => Some(Prompt {
                title: "Updating Koyo",
                said,
                does: Does::Work { percent },
            }),
        }
    }

    /// `shape` doing what the prompt does, in `p`'s colours: filled and pressed to take the
    /// offer, or the ring and "Updating…" while it's under way.
    fn act(&self, shape: Stateful<Div>, p: Palette) -> Stateful<Div> {
        match self.does {
            Does::Offer { label, color } => shape
                .bg(color)
                .text_color(gpui_kit::white())
                .cursor_pointer()
                .hover(move |shape| shape.bg(color.opacity(PRESSABLE)))
                .on_click(|_, _, cx| updates::act(cx))
                .child(label),
            Does::Work { percent } => shape
                .bg(p.hover)
                .text_color(p.muted)
                .child(
                    ring(percent.unwrap_or(0))
                        .size(px(RING))
                        .text_color(p.accent),
                )
                .child("Updating"),
        }
    }

    /// The pill: what the prompt does, round, all there is to say under the pointer.
    fn pill(self, p: Palette) -> AnyElement {
        let said = self.said.clone();
        let shape = crate::button::bare("update-pill")
            .debug_selector(|| "update-pill".to_owned())
            .h(px(PILL))
            .px(px(9.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded_full()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .tooltip(move |window, cx| Tooltip::new(said.clone()).build(window, cx));
        self.act(shape, p).into_any_element()
    }

    /// The card: a band with what it's about over a button that does what the prompt does, all
    /// there is to say under the pointer, on a card as wide as the sidebar.
    fn card(self, p: Palette) -> AnyElement {
        let said = self.said.clone();
        let band = div()
            .py(px(CARD_PADDING))
            .flex()
            .justify_center()
            .bg(p.hover)
            .text_color(p.text)
            .child(self.title);
        let button = crate::button::bare("update-card-button")
            .debug_selector(|| "update-card-button".to_owned())
            .h(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(BUTTON_ROUNDED));
        let card = div()
            .id("update-card")
            .debug_selector(|| "update-card".to_owned())
            .flex_shrink_0()
            .mb_2()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(CARD_ROUNDED))
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .tooltip(move |window, cx| Tooltip::new(said.clone()).build(window, cx));
        theme::card::floating(card, p)
            .child(band)
            .child(div().p(px(CARD_PADDING)).child(self.act(button, p)))
            .into_any_element()
    }
}

/// Has `cx`'s shell drawn again as the update moves; none for a build that doesn't update
/// itself, which has nothing to show.
pub(super) fn observe(cx: &mut Context<Shell>) -> Option<Subscription> {
    updates::observed(cx).map(|updates| cx.observe(&updates, |_, _, cx| cx.notify()))
}

/// The pill for the window's top row; none while there's nothing to do.
pub(super) fn pill(cx: &App) -> Option<AnyElement> {
    let p = theme::palette(cx);
    Prompt::of(updates::shown(cx), p).map(|prompt| prompt.pill(p))
}

/// The card for the foot of the sidebar; none while there's nothing to do.
pub(super) fn card(cx: &App) -> Option<AnyElement> {
    let p = theme::palette(cx);
    Prompt::of(updates::shown(cx), p).map(|prompt| prompt.card(p))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        AnyWindowHandle, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, px,
    };

    use crate::settings::{self, Tabs};
    use crate::shell::ToggleSidebar;
    use crate::test_support::{draw, shell_window};
    use crate::theme;
    use crate::updates::testing::{Koyo, koyo, until_it_says};
    use crate::updates::{self, Shown};

    fn drawn(
        name: &'static str,
        window: AnyWindowHandle,
        cx: &mut TestAppContext,
    ) -> Option<Bounds<Pixels>> {
        draw(window, cx);
        VisualTestContext::from_window(window, cx).debug_bounds(name)
    }

    /// With an offer, the open sidebar has the card at its foot and no pill is in the top row;
    /// the sidebar closed, the pill is, after the sidebar's toggle; a click on either takes the
    /// offer, and both stay through the update and after it failed.
    #[gpui_kit::test]
    fn an_offer_is_a_card_in_the_sidebar_or_a_pill_with_it_closed(cx: &mut TestAppContext) {
        cx.update(crate::test_support::init);
        let koyo = koyo("update-pill", true, cx);
        let (window, _shell) = shell_window(cx);
        assert_eq!(
            drawn("update-card", window, cx),
            None,
            "a card with nothing to offer"
        );
        assert_eq!(
            drawn("update-pill", window, cx),
            None,
            "a pill with nothing to offer"
        );

        koyo.announce("9.0.0");
        Koyo::an_hour_on(cx);
        for tabs in [Tabs::Sidebar, Tabs::TopRail] {
            cx.update(|cx| settings::update(cx, |settings| settings.tabs = tabs));
            let card = drawn("update-card", window, cx).expect("an offer shows no card");
            let foot = drawn("sidebar-foot", window, cx).expect("the sidebar's foot");
            assert!(
                card.bottom() <= foot.top(),
                "{tabs:?}: the card isn't over the foot"
            );
            assert_eq!(
                drawn("update-pill", window, cx),
                None,
                "{tabs:?}: a pill too"
            );
        }

        let at = drawn("update-card-button", window, cx).unwrap().center();
        let held = koyo.hold_download();
        VisualTestContext::from_window(window, cx).simulate_click(at, Modifiers::none());
        assert!(
            matches!(cx.read(updates::shown), Shown::Working { .. }),
            "a click on the card didn't start the update"
        );
        assert!(
            drawn("update-card", window, cx).is_some(),
            "the card went while it updates"
        );

        cx.dispatch_action(window, ToggleSidebar);
        let pill = drawn("update-pill", window, cx).expect("no pill with the sidebar closed");
        assert!(
            pill.bottom() <= px(theme::TITLE_BAR_HEIGHT),
            "the pill isn't in the top row"
        );

        drop(held);
        until_it_says("Retry Update", cx);
        assert!(
            drawn("update-pill", window, cx).is_some(),
            "a failed update shows no pill"
        );
    }
}
