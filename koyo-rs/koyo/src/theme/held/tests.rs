//! The pill is near-black with a thin grey line round it, whatever the appearance, and says
//! who has the pane with the person's one thing to do about it.

use gpui_kit::{
    Action, AppContext as _, Background, Edges, Modifiers, TestAppContext, VisualTestContext,
    point, px,
};

use super::{EDGE, FILL, STOP, TAKE};
use crate::browser::control::Actor;
use crate::test_support::{draw, open_page_view, shell_on};
use crate::theme::card::HAIRLINE;
use crate::theme::{UseDarkTheme, UseLightTheme};

#[gpui_kit::test]
fn the_pill_over_a_page_an_agent_holds_is_near_black_with_a_grey_line_in_either_appearance(
    cx: &mut TestAppContext,
) {
    let (window, shell, _) = shell_on("held-pill", cx);
    let view = open_page_view(window, &shell, "https://example.com/", cx);
    let agent = Actor {
        id: "a".into(),
        label: "claude-code:7f3a".into(),
    };
    view.update(cx, |view, cx| view.agent_claims(agent, false, None, cx).unwrap());

    let appearances: [(&dyn Action, &str); 2] = [(&UseLightTheme, "light"), (&UseDarkTheme, "dark")];
    for (appearance, name) in appearances {
        cx.update(|cx| cx.dispatch_action(appearance));
        draw(window, cx);
        let (quads, scale) = cx
            .update_window(window, |_, window, _| (window.painted_quads(), window.scale_factor()))
            .unwrap();
        let fill = Background::from(FILL);
        let line = (quads.iter().find(|quad| quad.border_color == EDGE))
            .unwrap_or_else(|| panic!("the pill's grey line, {name}"));
        assert_eq!(line.border_widths, Edges::all(px(HAIRLINE).scale(scale)), "a hairline wide, {name}");
        let half = line.bounds.size.height / 2.;
        assert!(line.corner_radii.top_left >= half, "round at its ends, {name}: {:?}", line.corner_radii);
        let fill = (quads.iter().find(|quad| quad.bounds == line.bounds && quad.background == fill))
            .unwrap_or_else(|| panic!("the pill's fill, {name}"));
        assert_eq!(fill.corner_radii, line.corner_radii, "as round as its line, {name}");
    }
}

#[gpui_kit::test]
fn the_pill_offers_a_white_take_control_while_an_agent_has_the_page_and_a_grey_stop_once_the_person_took_it(
    cx: &mut TestAppContext,
) {
    let (window, shell, _) = shell_on("held-states", cx);
    let view = open_page_view(window, &shell, "https://example.com/", cx);
    let agent = Actor {
        id: "a".into(),
        label: "claude-code:7f3a".into(),
    };
    view.update(cx, |view, cx| view.agent_claims(agent, false, None, cx).unwrap());
    draw(window, cx);
    let take = button_of(TAKE.0, window, cx).expect("a white Take control");
    assert!(button_of(STOP.0, window, cx).is_none(), "no Stop while the agent has it");

    let (center, scale) = (take.center(), painted_scale(window, cx));
    let at = point(px(center.x.as_f32() / scale), px(center.y.as_f32() / scale));
    VisualTestContext::from_window(window, cx).simulate_click(at, Modifiers::default());
    draw(window, cx);
    assert!(button_of(STOP.0, window, cx).is_some(), "Stop once the person took the page");
    assert!(button_of(TAKE.0, window, cx).is_none(), "no Take control in the person's hands");
}

/// Where a button filled in `fill` is painted in `window`, in device pixels.
fn button_of(
    fill: gpui_kit::Hsla,
    window: gpui_kit::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> Option<gpui_kit::Bounds<gpui_kit::ScaledPixels>> {
    let quads = cx.update_window(window, |_, window, _| window.painted_quads()).unwrap();
    let fill = Background::from(fill);
    quads.iter().find(|quad| quad.background == fill).map(|quad| quad.bounds)
}

/// How many device pixels a pixel of `window` is.
fn painted_scale(window: gpui_kit::AnyWindowHandle, cx: &mut TestAppContext) -> f32 {
    cx.update_window(window, |_, window, _| window.scale_factor()).unwrap()
}
