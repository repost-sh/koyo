//! The sidebar's frame: its width, the grab strip that resizes it (`elements::resize_handle`),
//! and its slide in and out. The sidebar stands on the window's glass, as the Mac's own app's
//! does, under the top rail or the sidebar's top row: no card round it, only the panes' islands
//! beside it have one (`theme::card::island`). Settings' own pages are the Settings tab's
//! content, on an island, not in this frame (`settings_view/page_list.rs`).

use gpui_kit::{
    AnyElement, App, Context, Empty, InteractiveElement as _, IntoElement, ParentElement,
    Render, RenderOnce, Styled as _, Window, div, px,
};

use crate::shell::resize_handle;
use crate::theme::{self, on_mac};

/// How far in from the sidebar's sides what's in it starts, as far as the apps' list is from the
/// screen's sides, and from its top and bottom.
const SIDE: f32 = on_mac(16.);
const PADDING: f32 = 8.;

/// How wide what's in a sidebar `width` wide may be.
pub(super) fn inside(width: f32) -> f32 {
    width - 2. * SIDE - theme::GUTTER
}

/// A sidebar of the given width on the glass, ending a gutter short of the islands beside it.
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let inside = div()
            .debug_selector(|| "sidebar-inside".to_owned())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px(px(SIDE))
            .py(px(PADDING))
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
            .child(inside)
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

    /// The sidebar stands on the glass the rail is on, wherever the tabs are, with no card round
    /// it: nothing is painted over all of it, neither a fill nor a hairline, and down its side,
    /// past what's in it, and on across the gutter to the island beside it, it's bare glass.
    #[gpui_kit::test]
    fn the_sidebar_stands_on_the_glass_with_no_card_round_it(cx: &mut TestAppContext) {
        let (window, _) = shell_on_chat("sidebar-on-the-glass", cx);
        for tabs in Tabs::ALL {
            cx.update(|cx| settings::update(cx, |settings| settings.tabs = tabs));
            draw(window, cx);
            let visual = &mut VisualTestContext::from_window(window, cx);
            let rail = match tabs {
                Tabs::TopRail => "rail-title",
                Tabs::Sidebar => "sidebar-top",
            };
            let rail = visual.debug_bounds(rail).unwrap().center();
            let inside = visual.debug_bounds("sidebar-inside").unwrap();
            let island = visual.debug_bounds("shell-card").unwrap();
            assert_eq!(island.left(), inside.right() + px(theme::GUTTER), "{tabs:?}");
            let over = visual.update(|window, _| {
                let scaled = inside.scale(window.scale_factor());
                let over = |quad: &Quad| {
                    quad.bounds.size.width >= scaled.size.width
                        && quad.bounds.size.height >= scaled.size.height
                        && quad.bounds.left() <= scaled.left()
                        && quad.bounds.right() >= scaled.right()
                };
                (window.painted_quads().into_iter())
                    .filter(over)
                    .filter(|quad| {
                        let edged = quad.border_widths != Edges::default();
                        !quad.background.is_transparent() || (edged && quad.border_color.a > 0.)
                    })
                    .count()
            });
            assert_eq!(over, painted(rail, window, cx).len(), "{tabs:?}: only the glass under it");
            let glass = painted(rail, window, cx);
            let mut x = inside.right() - px(1.);
            while x < island.left() {
                let at = point(x, inside.center().y);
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
