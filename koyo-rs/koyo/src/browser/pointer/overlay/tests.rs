//! The glow round a page an agent holds is as round as the page's view, so none of it shows
//! past the corners of the page's island.

use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Background, ScaledPixels, TestAppContext, px, transparent_black};

use crate::browser::control::Actor;
use crate::test_support::{draw, open_page_view, shell_on};
use crate::theme;

/// The hairline at the glow's edge lies on the page's edge, round at the corners the page's
/// view rounds, the island's foot among them, and square at the rest.
#[gpui_kit::test]
fn the_glow_of_a_page_an_agent_holds_is_as_round_as_its_view(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("glow-corners", cx);
    let view = open_page_view(window, &shell, "https://example.com/", cx);
    let agent = Actor {
        id: "a".into(),
        label: "claude-code:7f3a".into(),
    };
    let long_ago = Instant::now().checked_sub(Duration::from_secs(5)).expect("a time before now");
    view.update(cx, |view, cx| {
        view.agent_claims(agent, false, None, cx).unwrap();
        view.marks.glow.set(true, long_ago);
    });
    draw(window, cx);

    let (pane, placed) = view.read_with(cx, |view, _| (view.pane, view.rounded));
    assert!(placed.bottom_left && placed.bottom_right, "the island's foot is rounded: {placed:?}");
    let (_, shown) = crate::marks::find(&format!("page-{pane}")).expect("where the page is drawn");
    let (quads, scale) = cx
        .update_window(window, |_, window, _| (window.painted_quads(), window.scale_factor()))
        .unwrap();
    let clear = Background::from(transparent_black());
    let hairline = (quads.iter())
        .find(|quad| {
            quad.bounds == shown.scale(scale) && quad.background == clear && quad.border_color.a > 0.
        })
        .expect("the hairline at the glow's edge");
    let radius = px(theme::card::INSIDE_RADIUS).scale(scale);
    let radii = placed.map(|&round| if round { radius } else { ScaledPixels::default() });
    assert_eq!(hairline.corner_radii, radii, "as round as the view");
}
