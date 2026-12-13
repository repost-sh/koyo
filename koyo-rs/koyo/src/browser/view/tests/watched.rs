//! A page an agent holds, as the person watches it: their press, their keys and the toolbar
//! take nothing from the agent, and Take control makes the page theirs.

use gpui_kit::{AppContext as _, TestAppContext, px};

use super::start_page;
use crate::browser::control::Leased as _;
use crate::browser::BrowserView;
use crate::test_support::draw;

#[gpui_kit::test]
fn a_page_an_agent_holds_takes_nothing_from_the_person_until_they_take_control(
    cx: &mut TestAppContext,
) {
    use crate::browser::control::Actor;
    use crate::keyboard::{self, Holder, Part};
    use crate::native::menus::Refusal;
    use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, point};
    use koyo_browser_ipc::Go;

    let (window, view) = start_page(cx);
    (cx.update_window(window, |_, window, _| window.activate_window())).unwrap();
    (cx.update_window(window, |_, window, cx| {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
    }))
    .unwrap();
    draw(window, cx);
    let pane = view.read_with(cx, |view, _| view.pane);
    assert_eq!(keyboard::holder(window), Some(Holder::Page(pane)));
    let agent = Actor {
        id: "a".into(),
        label: "claude-code:7f3a".into(),
    };
    view.update(cx, |view, cx| view.agent_claims(agent.clone(), false, None, cx))
        .unwrap();
    draw(window, cx);
    let watched = Holder::Gpui(Part::Watched(pane));
    assert_eq!(keyboard::holder(window), Some(watched), "the person's keys go elsewhere");
    let gate = |cx: &mut TestAppContext| {
        window
            .update(cx, |_, window, cx| view.read(cx).menu_gate(window))
            .unwrap()
    };
    assert_eq!(gate(cx), Err(Refusal::Agent));
    let press = MouseDownEvent {
        position: point(px(200.), px(150.)),
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    };
    window
        .update(cx, |_, window, cx| {
            view.update(cx, |view, cx| view.pressed_at(&press, window, cx));
        })
        .unwrap();
    view.update(cx, |view, cx| view.go(Go::Reload, cx));
    view.read_with(cx, |view, _| {
        assert_eq!(view.agent_holding(), Some(&agent), "a press by mistake stops nothing");
    });
    assert_eq!(gate(cx), Err(Refusal::Agent));

    view.update(cx, BrowserView::take_control);
    draw(window, cx);
    view.read_with(cx, |view, _| assert!(view.lease.control.person_holds()));
    let theirs = Some(Holder::Page(pane));
    assert_eq!(keyboard::holder(window), theirs, "the keys are the page's again");
    assert_eq!(gate(cx), Ok(()), "the person's menu shows");
}
