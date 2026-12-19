//! The launcher in a pane: a branch shown with no tab has one, the first tab opened takes its
//! place, what's typed in one stays while the person is in another tab, and a kind's tile
//! clicked opens it there.

use gpui_kit::TestAppContext;

use super::{Kind, kind, launch, shell};
use crate::test_support::tabs;
use crate::shell::spaces::NextTab;
use crate::test_support::{act, click, close_shown, launcher_in, open_page, press};

#[gpui_kit::test]
fn a_branch_with_no_tab_shows_a_launcher_pane_whose_place_the_first_tab_opened_takes(
    cx: &mut TestAppContext,
) {
    let (window, shell, _) = shell("launcher-pane-empty", cx);
    assert!(launcher_in(&shell, cx).is_some(), "the person is in a launcher pane");
    assert_eq!(tabs(&shell, cx).len(), 1);

    open_page(window, &shell, Some("https://example.com/"), cx);
    cx.run_until_parked();
    assert!(launcher_in(&shell, cx).is_none());
    assert_eq!(tabs(&shell, cx).len(), 1, "the page took the launcher's place");

    close_shown(window, &shell, cx);
    assert!(launcher_in(&shell, cx).is_some(), "with its last tab closed, a launcher again");
    assert_eq!(tabs(&shell, cx).len(), 1);
}

#[gpui_kit::test]
fn text_typed_in_a_launcher_pane_stays_while_the_person_is_elsewhere(cx: &mut TestAppContext) {
    let (window, shell, _) = shell("launcher-pane-kept", cx);
    open_page(window, &shell, Some("https://example.com/"), cx);
    let (launcher_window, launcher) = launch(window, &shell, cx);
    press(launcher_window, "tab", cx);
    cx.simulate_input(launcher_window, "half a thought");
    click(window, "tab-0-0-0", cx);
    assert!(launcher_in(&shell, cx).is_none(), "the page's tab shown");
    act(window, NextTab, cx);
    assert_eq!(launcher_in(&shell, cx), Some(launcher.clone()), "the same launcher");
    let (typed, kind) = cx.read(|cx| {
        let launcher = launcher.read(cx);
        (launcher.input.read(cx).value().to_string(), launcher.kind)
    });
    assert_eq!((typed.as_str(), kind), ("half a thought", Kind::Chat));
}

/// A kind's tile, clicked with nothing typed, opens that kind in the launcher's place.
#[gpui_kit::test]
fn a_kinds_tile_clicked_opens_it_in_the_launchers_place(cx: &mut TestAppContext) {
    let (window, shell, _) = shell("launcher-tile", cx);
    let (launcher_window, launcher) = launch(window, &shell, cx);
    assert_eq!(kind(&launcher, cx), Kind::Browser);
    click(launcher_window, "launcher-tile-Device", cx);
    cx.run_until_parked();
    assert!(launcher_in(&shell, cx).is_none(), "what it opened took its place");
    assert_eq!(tabs(&shell, cx), ["[Devices]"]);
}
