//! Which corners of a page's view are rounded: those it shares with its island, however the
//! frame that places it was drawn. And what's painted behind the view, which ends inside it.

use std::time::Duration;

use gpui_kit::{AppContext as _, Background, Corners, Entity, ScaledPixels, TestAppContext, px};
use koyo_browser_ipc::Cursor;

use crate::browser::BrowserView;
use crate::budget::built_after;
use crate::test_support::{draw, open_page_view, shell_on};
use crate::theme;

fn rounded(view: &Entity<BrowserView>, cx: &mut TestAppContext) -> Corners<bool> {
    view.read_with(cx, |view, _| view.rounded)
}

/// A page fills its pane's island to its foot, so its view rounds the island's
/// bottom corners. A frame that builds only the page, as the cursor over a link changes it,
/// draws the island around it as it was last frame, and the page keeps its corners.
#[gpui_kit::test]
fn a_page_built_alone_keeps_the_corners_it_shares_with_its_island(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("page-corners-alone", cx);
    let view = open_page_view(window, &shell, "https://example.com/", cx);
    let placed = rounded(&view, cx);
    assert!(placed.bottom_left && placed.bottom_right, "the island's foot is rounded: {placed:?}");

    let built = built_after(window, cx, |cx| {
        view.update(cx, |view, cx| view.cursor_changed(Cursor::Pointer, cx));
    });
    assert_eq!(built.shell, 0, "the cursor builds the page alone");
    assert_eq!(rounded(&view, cx), placed, "the page built alone");

    view.update(cx, |view, cx| view.progressed(40, cx));
    draw(window, cx);
    assert_eq!(rounded(&view, cx), placed, "the page loading");
}

/// A page full screen is on no island and rounds nothing; back in its pane, it rounds what it
/// shares with the pane's island again.
#[gpui_kit::test]
fn a_page_full_screen_is_square_and_rounded_again_back_in_its_pane(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("page-corners-full-screen", cx);
    let view = open_page_view(window, &shell, "https://example.com/", cx);
    let placed = rounded(&view, cx);
    assert!(placed.bottom_left && placed.bottom_right, "the island's foot is rounded: {placed:?}");

    view.update(cx, |view, cx| view.fullscreen_changed(true, cx));
    draw(window, cx);
    assert!(view.read_with(cx, |view, _| view.fills_screen()), "the page fills the screen");
    assert_eq!(rounded(&view, cx), Corners::default(), "full screen");

    view.update(cx, |view, cx| view.fullscreen_changed(false, cx));
    draw(window, cx);
    assert_eq!(rounded(&view, cx), placed, "back in its pane");
}

/// What's behind a page's view is its canvas's colour, a device pixel inside the view all round
/// and as round as the view where the view is, by that pixel less: none of it lies under the
/// view's own edge, where it showed through as a lighter line round a dark page's corner.
#[gpui_kit::test]
fn the_canvas_behind_a_page_ends_a_pixel_inside_its_view(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("page-canvas-inside", cx);
    let view = open_page_view(window, &shell, "https://example.com/", cx);
    view.update(cx, |view, cx| {
        view.painted([18, 52, 86], cx);
        view.presented(cx);
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    draw(window, cx);
    let (pane, colour) = view.read_with(cx, |view, _| (view.pane, view.canvas.expect("its canvas")));
    let (_, shown) = crate::marks::find(&format!("page-{pane}")).expect("where the page is drawn");
    let (quads, scale) = cx
        .update_window(window, |_, window, _| (window.painted_quads(), window.scale_factor()))
        .unwrap();
    let filled = Background::from(colour);
    let canvas = (quads.iter().find(|quad| quad.background == filled)).expect("the canvas behind the page");
    let pixel = px(1.) / scale;
    assert_eq!(canvas.bounds, shown.inset(pixel).scale(scale), "a pixel inside {shown:?}");
    let radius = (px(theme::card::INSIDE_RADIUS) - pixel).scale(scale);
    let placed = rounded(&view, cx);
    assert!(placed.bottom_left && placed.bottom_right, "the island's foot is rounded: {placed:?}");
    let radii = placed.map(|&round| if round { radius } else { ScaledPixels::default() });
    assert_eq!(canvas.corner_radii, radii, "as round as the view, less the pixel");
}
