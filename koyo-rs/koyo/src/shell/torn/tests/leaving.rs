//! A page the main window holds asks whether the person may leave it only in that window, so a
//! quit from a window torn off opens the main window again first if it was closed.

use gpui_kit::TestAppContext;

use super::{close, drag_tab, pane_middle, torn, two_tabs};
use crate::test_support::open_page;

#[gpui_kit::test]
fn the_main_window_closed_with_a_page_is_opened_again_to_ask(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-leaving", cx);
    open_page(window, &shell, Some("https://example.com/"), cx);
    let out = pane_middle(window, &shell, cx);
    drag_tab(window, 0, out, cx);
    let (_, torn_shell) = torn(&shell, 1, cx).expect("the tab's window opened");
    let asks =
        |cx: &mut TestAppContext| cx.read(|cx| torn_shell.read(cx).main_closed_holding_pages(cx));
    assert!(!asks(cx), "the main window is open");
    close(window, cx);
    assert!(asks(cx), "closed, holding a page");
}
