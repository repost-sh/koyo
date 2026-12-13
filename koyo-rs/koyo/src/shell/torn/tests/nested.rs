//! A tab torn off a window torn off: it opens in a window of its own, the window it came from
//! lists it dimmed, and it goes back there as its window closes.

use gpui_kit::{TestAppContext, VisualTestContext};

use super::{close, drag_tab, pane_middle, pane_middle_of, torn, two_tabs};
use crate::model::{NewPane, Spot, Win};
use crate::test_support::{draw, drawn};

#[gpui_kit::test]
fn a_tab_torn_off_a_torn_window_opens_in_its_own_and_goes_back_there(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-nested", cx);
    let out = pane_middle(window, &shell, cx);
    drag_tab(window, 0, out, cx);
    let (first, _) = torn(&shell, 1, cx).expect("the tab's window opened");
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(Win::Torn(1), NewPane::Chat);
            cx.notify();
        });
    });
    draw(first, cx);

    let out = pane_middle_of(first, &shell, Win::Torn(1), cx);
    drag_tab(first, 2, out, cx);
    let (second, _) = torn(&shell, 2, cx).expect("a window of its own, torn off the first");
    draw(first, cx);
    let (from, holder, key) = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let key = workspace.unit(0, 0).map(|unit| unit.tabs()[2].first().id);
        let from = workspace.torn_window(2).map(|torn| torn.from);
        (from, workspace.holder_of(Spot::Checkout(0, 0, 2)), key)
    });
    assert_eq!((from, holder), (Some(Win::Torn(1)), Win::Torn(2)));
    let key = key.expect("the tab");
    assert!(
        drawn(first, format!("sidebar-tab-away-{key}"), cx).is_some(),
        "the first window lists it dimmed"
    );

    assert!(VisualTestContext::from_window(second, cx).simulate_close());
    close(second, cx);
    let holder =
        cx.read(|cx| (shell.read(cx).shared.read(cx).workspace).holder_of(Spot::Checkout(0, 0, 2)));
    assert_eq!(holder, Win::Torn(1), "back in the window it came from");
}
