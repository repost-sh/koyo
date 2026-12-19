//! The sidebar's rows as they scroll: the unpinned pages' with the projects', under the pinned
//! tiles, which stay; and the rows fading at an edge there's more past.

use super::tab_places::{bounds, with_pages, within};
use crate::model::tests::chat;
use crate::settings::{LoosePages, SetLoosePages, SetTabs, Tabs};
use crate::test_support::{act, draw, shell_on_chat};
use gpui_kit::{AppContext as _, TestAppContext, point, px};

/// With the tabs in the sidebar the unpinned pages' rows and New Tab's are in the one scroll area
/// with the projects, shared or each space's own, and the address bar and the pinned tiles over
/// it stay out of it; the foot floats over its end.
#[gpui_kit::test]
fn the_unpinned_rows_scroll_with_the_projects_under_the_pinned_tiles(cx: &mut TestAppContext) {
    let (window, _) = with_pages("sidebar-tabs-scroll", cx);
    act(window, SetTabs(Tabs::Sidebar), cx);
    for pages in [LoosePages::Shared, LoosePages::PerSpace] {
        act(window, SetLoosePages(pages), cx);
        let space = bounds(window, "sidebar-space", cx);
        let scrolled = [
            "sidebar-unpinned-0",
            "sidebar-new-page",
            "sidebar-project-0",
            "tab-0-0-0",
        ];
        for selector in scrolled {
            let row = bounds(window, selector, cx);
            assert!(
                within(row, space),
                "{pages:?}: {selector} {row:?} in {space:?}"
            );
        }
        for selector in ["sidebar-address", "sidebar-pinned"] {
            let fixed = bounds(window, selector, cx);
            assert!(
                fixed.bottom() <= space.top(),
                "{pages:?}: {selector} {fixed:?} over it"
            );
        }
        let foot = bounds(window, "sidebar-foot", cx);
        assert!(
            within(foot, space),
            "{pages:?}: the foot {foot:?} over its end, in {space:?}"
        );
    }
}

/// The scrolling rows fade at an edge while there's more past it, the whole width of them and no
/// further than the area they scroll in, and not at an end they're scrolled to; what's still over
/// them isn't in it. Scrolled to the bottom, the last row ends clear of the foot floating there.
#[gpui_kit::test]
fn the_scrolling_rows_fade_at_an_edge_theres_more_past(cx: &mut TestAppContext) {
    let (window, shell) = shell_on_chat("sidebar-edge-fade", cx);
    act(window, SetTabs(Tabs::Sidebar), cx);
    let fades = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, _| {
            let scale = window.scale_factor();
            let unscaled = |length: gpui_kit::ScaledPixels| px(length.0 / scale);
            (window.painted_edge_fades().into_iter())
                .map(|(at, top, bottom)| {
                    let (from, to) = (unscaled(at.top()), unscaled(at.bottom()));
                    ((from, to), unscaled(top), unscaled(bottom))
                })
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    assert_eq!(fades(cx), [], "they fit");

    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            for _ in 0..60 {
                shared.workspace.push_tab(by, chat("a tab"));
            }
            cx.notify();
        });
    });
    draw(window, cx);
    let space = bounds(window, "sidebar-space", cx);
    let whole = (space.top(), space.bottom());
    let full = px(super::super::edge_fade::FADE);
    let scrolled = |to: Option<f32>, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            let scroll = &shell.sidebar_scroll;
            let down = to.map_or(scroll.max_offset().y, px);
            scroll.set_offset(point(px(0.), -down));
            cx.notify();
        });
        draw(window, cx);
        fades(cx)
    };
    assert_eq!(
        scrolled(Some(0.), cx),
        [(whole, px(0.), full)],
        "at the top"
    );
    assert_eq!(scrolled(Some(200.), cx), [(whole, full, full)], "between");
    assert_eq!(scrolled(None, cx), [(whole, full, px(0.))], "at the bottom");
    let (last, foot) = (bounds(window, "tab-0-0-60", cx), bounds(window, "sidebar-foot", cx));
    assert!(last.bottom() <= foot.top(), "the last row {last:?} clear of the foot {foot:?}");
}
