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
pub(super) const PADDING: f32 = 8.;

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
    use gpui_kit::{Corners, Edges, TestAppContext, VisualTestContext, point, px};

    use crate::settings::{self, Tabs};
    use crate::shell::sidebar::tests::painted;
    use crate::test_support::{draw, shell_on_chat};
    use crate::theme;

    /// The sidebar is on a card of its own, as the islands are, wherever the tabs are: the card's
    /// colour, every corner rounded, no edge, and the glass the rail is on between it and the
    /// island beside it, a gutter wide, with no hairline.
    #[gpui_kit::test]
    fn the_sidebar_is_on_a_card_of_its_own_a_gutter_from_the_island(cx: &mut TestAppContext) {
        let (window, _) = shell_on_chat("sidebar-on-its-card", cx);
        let card = cx.read(|cx| theme::palette(cx).card);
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
            let quad = visual.update(|window, _| {
                let at = surface.scale(window.scale_factor());
                let radius = px(theme::CARD_RADIUS).scale(window.scale_factor());
                let quads = window.painted_quads();
                let quad = quads.into_iter().find(|quad| quad.bounds == at);
                quad.map(|quad| (quad, radius))
            });
            let (quad, radius) = quad.unwrap_or_else(|| panic!("{tabs:?}: no card under the sidebar"));
            assert_eq!(quad.background, card.into(), "{tabs:?}");
            assert_eq!(quad.corner_radii, Corners::all(radius), "{tabs:?}");
            assert_eq!(quad.border_widths, Edges::default(), "{tabs:?}");
            let glass = painted(rail, window, cx);
            let mut x = surface.right() + px(0.5);
            while x < island.left() {
                let at = point(x, surface.center().y);
                assert_eq!(painted(at, window, cx), glass, "{tabs:?}, no hairline at {x:?}");
                x += px(0.5);
            }
        }
    }

    /// The island beside the sidebar is a rounded card of its own, every corner of it, the left
    /// ones where it meets the sidebar and the rail among them: nothing squares or clips one, and
    /// it has no edge.
    #[gpui_kit::test]
    fn the_island_beside_the_sidebar_is_rounded_at_every_corner(cx: &mut TestAppContext) {
        let (window, _) = shell_on_chat("island-beside-the-sidebar", cx);
        let card = cx.read(|cx| theme::palette(cx).card);
        for tabs in Tabs::ALL {
            cx.update(|cx| settings::update(cx, |settings| settings.tabs = tabs));
            draw(window, cx);
            let visual = &mut VisualTestContext::from_window(window, cx);
            let at = visual.debug_bounds("shell-card").unwrap();
            let island = visual.update(|window, _| {
                let at = at.scale(window.scale_factor());
                let radius = px(theme::CARD_RADIUS).scale(window.scale_factor());
                let quads = window.painted_quads();
                let island = quads.into_iter().find(|quad| quad.bounds == at);
                island.map(|island| (island, radius))
            });
            let (island, radius) = island.unwrap_or_else(|| panic!("{tabs:?}: no island over {at:?}"));
            assert_eq!(island.background, card.into(), "{tabs:?}");
            assert_eq!(island.corner_radii, Corners::all(radius), "{tabs:?}");
            assert_eq!(island.border_widths, Edges::default(), "{tabs:?}");
            let shown = island.content_mask.bounds.intersect(&island.bounds);
            assert_eq!(shown, island.bounds, "{tabs:?}");
        }
    }
}
