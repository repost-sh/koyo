//! The sidebar's frame: its width, the card it sits on, the grab strip that resizes it
//! (`elements::resize_handle`), and its slide in and out. The card is an island as the panes'
//! are (`theme::card::island`), the glass round it as the gutter, under the top rail or the
//! sidebar's top row. Settings' own pages are the Settings tab's content, on an island, not in
//! this frame (`settings_view/page_list.rs`).

use gpui_kit::{
    AnyElement, App, Context, Empty, InteractiveElement as _, IntoElement, ParentElement,
    Render, RenderOnce, Styled as _, Window, div, px,
};

use crate::shell::resize_handle;
use crate::theme::{self, card::island};

/// How far in from the card's edge what's on it starts.
const PADDING: f32 = 8.;

/// A sidebar of the given width on a card of its own, a gutter's margin before the islands.
#[derive(IntoElement)]
pub struct SidebarFrame {
    width: f32,
    children: Vec<AnyElement>,
}

impl SidebarFrame {
    pub fn new(width: f32) -> Self {
        SidebarFrame {
            width,
            children: Vec::new(),
        }
    }
}

impl ParentElement for SidebarFrame {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let card = island(theme::palette(cx))
            .debug_selector(|| "sidebar-card".to_owned())
            .flex_1()
            .flex()
            .flex_col()
            .p(px(PADDING))
            .children(self.children);
        div()
            .relative()
            .w(px(self.width))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .pr(px(theme::GUTTER))
            .child(card)
            .child(resize_handle("sidebar-resize", SidebarResize).right_0())
    }
}

/// The drag payload while the sidebar's right border is being dragged.
#[derive(Clone)]
pub struct SidebarResize;

impl Render for SidebarResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// Shows the revealed part of a `width`-wide sidebar, sliding it out from under the left edge
/// so its contents keep their layout while it moves.
pub fn slide_out(sidebar: impl IntoElement, width: f32, reveal: f32) -> impl IntoElement {
    div()
        .w(px(width * reveal))
        .flex_shrink_0()
        .h_full()
        .flex()
        .overflow_hidden()
        .child(
            div()
                .flex_shrink_0()
                .h_full()
                .relative()
                .left(px(width * (reveal - 1.)))
                .child(sidebar),
        )
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, Corners, Edges, Pixels, Quad, TestAppContext, VisualTestContext, point, px};

    use crate::settings::{self, Tabs};
    use crate::shell::sidebar::tests::painted;
    use crate::test_support::{draw, shell_on_chat};
    use crate::theme;

    /// The card painted over `at`, checked to be one: in the card's colour, every corner rounded,
    /// and a hairline round it, as round, painted over what's on it: the theme's, or the brighter
    /// one round where the person is when `here`.
    fn card_over(at: Bounds<Pixels>, here: bool, visual: &mut VisualTestContext, what: &str) -> Quad {
        let (quads, scale, p) = visual.update(|window, cx| {
            let scaled = at.scale(window.scale_factor());
            let over = |quad: &Quad| quad.bounds == scaled;
            let quads: Vec<Quad> = window.painted_quads().into_iter().filter(over).collect();
            (quads, window.scale_factor(), theme::palette(cx))
        });
        let radius = Corners::all(px(theme::CARD_RADIUS).scale(scale));
        let filled = |quad: &&Quad| !quad.background.is_transparent();
        let card = quads.iter().find(filled).unwrap_or_else(|| panic!("{what}: no card over {at:?}"));
        assert_eq!(card.background, p.card.into(), "{what}");
        assert_eq!(card.corner_radii, radius, "{what}");
        assert_eq!(card.border_widths, Edges::default(), "{what}");
        let edge = quads.last().unwrap_or_else(|| panic!("{what}: no hairline round {at:?}"));
        assert!(edge.background.is_transparent(), "{what}: the hairline fills nothing");
        assert_eq!(edge.border_widths, Edges::all(px(theme::card::HAIRLINE).scale(scale)), "{what}");
        let line = if here { p.focus_line } else { p.hairline };
        assert_eq!(edge.border_color, line, "{what}");
        assert_eq!(edge.corner_radii, radius, "{what}");
        *card
    }

    /// The sidebar is on a card of its own, as the islands are, wherever the tabs are: the card's
    /// colour, every corner rounded, the hairline round it, and the glass the rail is on between
    /// it and the island beside it, a gutter wide, with nothing drawn on it.
    #[gpui_kit::test]
    fn the_sidebar_is_on_a_card_of_its_own_a_gutter_from_the_island(cx: &mut TestAppContext) {
        let (window, _) = shell_on_chat("sidebar-on-its-card", cx);
        for tabs in Tabs::ALL {
            cx.update(|cx| settings::update(cx, |settings| settings.tabs = tabs));
            draw(window, cx);
            let visual = &mut VisualTestContext::from_window(window, cx);
            let rail = match tabs {
                Tabs::TopRail => "rail-title",
                Tabs::Sidebar => "sidebar-top",
            };
            let rail = visual.debug_bounds(rail).unwrap().center();
            let surface = visual.debug_bounds("sidebar-card").unwrap();
            let island = visual.debug_bounds("shell-card").unwrap();
            assert_eq!(island.left(), surface.right() + px(theme::GUTTER), "{tabs:?}");
            card_over(surface, false, visual, &format!("{tabs:?}, the sidebar"));
            let glass = painted(rail, window, cx);
            let mut x = surface.right() + px(0.5);
            while x < island.left() {
                let at = point(x, surface.center().y);
                assert_eq!(painted(at, window, cx), glass, "{tabs:?}, bare glass at {x:?}");
                x += px(0.5);
            }
        }
    }

    /// The island beside the sidebar is a rounded card of its own, every corner of it, the left
    /// ones where it meets the sidebar and the rail among them: nothing squares or clips one, and
    /// the hairline goes all the way round it, the brighter one as the person is in its pane.
    /// Right of it, a gutter away, a chat's details are on a card as round, the theme's hairline
    /// round it: the person is never in it.
    #[gpui_kit::test]
    fn the_island_beside_the_sidebar_is_rounded_at_every_corner(cx: &mut TestAppContext) {
        let (window, _) = shell_on_chat("island-beside-the-sidebar", cx);
        for tabs in Tabs::ALL {
            cx.update(|cx| settings::update(cx, |settings| settings.tabs = tabs));
            draw(window, cx);
            let visual = &mut VisualTestContext::from_window(window, cx);
            let beside = visual.debug_bounds("shell-card").unwrap();
            let details = visual.debug_bounds("chat-details-sidebar").unwrap();
            assert_eq!(details.right(), beside.right(), "{tabs:?}");
            let pane = Bounds::from_corners(
                beside.origin,
                point(details.left() - px(theme::GUTTER), beside.bottom()),
            );
            let island = card_over(pane, true, visual, &format!("{tabs:?}, the island"));
            let shown = island.content_mask.bounds.intersect(&island.bounds);
            assert_eq!(shown, island.bounds, "{tabs:?}");
            card_over(details, false, visual, &format!("{tabs:?}, the chat's details"));
        }
    }
}
