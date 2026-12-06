//! The pill is black with a thin grey line round it, whatever the appearance.

use gpui_kit::{Action, AppContext as _, Background, Edges, TestAppContext, px};

use super::{EDGE, FILL};
use crate::browser::control::Actor;
use crate::test_support::{draw, open_page_view, shell_on};
use crate::theme::card::HAIRLINE;
use crate::theme::{UseDarkTheme, UseLightTheme};

#[gpui_kit::test]
fn the_pill_over_a_page_an_agent_holds_is_black_with_a_grey_line_in_either_appearance(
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
        let black = Background::from(FILL);
        let line = (quads.iter().find(|quad| quad.border_color == EDGE))
            .unwrap_or_else(|| panic!("the pill's grey line, {name}"));
        assert_eq!(line.border_widths, Edges::all(px(HAIRLINE).scale(scale)), "a hairline wide, {name}");
        let half = line.bounds.size.height / 2.;
        assert!(line.corner_radii.top_left >= half, "round at its ends, {name}: {:?}", line.corner_radii);
        let fill = (quads.iter().find(|quad| quad.bounds == line.bounds && quad.background == black))
            .unwrap_or_else(|| panic!("the pill's black fill, {name}"));
        assert_eq!(fill.corner_radii, line.corner_radii, "as round as its line, {name}");
    }
}
