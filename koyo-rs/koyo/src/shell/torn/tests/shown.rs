//! What a window asks to see that another window holds is shown there, that window brought in
//! front: a pane the app has one of, and the Settings tab, the main window's alone.

use gpui_kit::TestAppContext;

use super::{drag_tab, pane_middle, shown, torn, two_tabs};
use crate::model::Win;
use crate::shell::Place;
use crate::test_support::{draw, press};

/// The pane of the tab at `tab` on the first checkout.
fn pane_of(
    shell: &gpui_kit::Entity<crate::shell::Shell>,
    tab: usize,
    cx: &mut TestAppContext,
) -> u64 {
    cx.read(|cx| {
        let unit = &shell.read(cx).shared.read(cx).workspace.projects[0].branches[0];
        unit.tabs()[tab].first().id
    })
}

#[gpui_kit::test]
fn a_pane_asked_for_shows_in_the_window_holding_it(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-shown", cx);
    let out = pane_middle(window, &shell, cx);
    drag_tab(window, 0, out, cx);
    let (torn_window, _) = torn(&shell, 1, cx).expect("the tab's window opened");
    let kept_pane = pane_of(&shell, 1, cx);
    let ask = |by: Win, at: (usize, usize, usize), pane: u64, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, |shared, cx| {
                shared.show_one(by, (at, pane), Place::Shown, cx);
            });
        });
        cx.run_until_parked();
    };

    shell.update(cx, |shell, cx| shell.pick_tab(0, 0, 0, cx));
    ask(Win::Torn(1), (0, 0, 1), kept_pane, cx);
    assert_eq!(
        shown(&shell, Win::Torn(1), cx).0,
        Some((0, 0, 0)),
        "the window torn off shows what it holds"
    );
    assert_eq!(
        shown(&shell, Win::Main, cx),
        (Some((0, 0, 1)), None),
        "shown where it's held"
    );
    draw(torn_window, cx);
}

#[gpui_kit::test]
fn settings_asked_for_in_a_torn_window_show_in_the_main_window(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-settings", cx);
    let out = pane_middle(window, &shell, cx);
    drag_tab(window, 0, out, cx);
    let (torn_window, _) = torn(&shell, 1, cx).expect("the tab's window opened");
    draw(torn_window, cx);
    press(torn_window, "cmd-,", cx);
    cx.run_until_parked();
    let shows = |by: Win, cx: &mut TestAppContext| {
        cx.read(|cx| (shell.read(cx).shared.read(cx).workspace.settings_shown(by)).is_some())
    };
    assert!(shows(Win::Main, cx), "the main window shows Settings");
    assert_eq!(
        cx.update(|cx| cx.active_window()),
        Some(window),
        "brought in front"
    );
    assert_eq!(
        shown(&shell, Win::Torn(1), cx).0,
        Some((0, 0, 0)),
        "the torn one as it was"
    );
}
