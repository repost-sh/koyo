//! What a change in one window costs another (`crate::budget`), held where it is: the budget
//! wanted is nothing at all in a window that shows nothing of what changed.

use gpui_kit::TestAppContext;

use super::{drag_tab, pane_middle, torn, two_tabs};
use crate::budget::{Built, built_again, ratchet};
use crate::model::{NewPane, Win};
use crate::test_support::draw;

/// A tab switch in the main window renders the window torn off once, which builds its shell and
/// what it reads of the shared state, and draws it once, though it shows nothing that changed.
#[gpui_kit::test]
fn a_tab_switch_in_the_main_window_costs_a_torn_one_a_frame(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-budget", cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(Win::Main, NewPane::Chat);
            cx.notify();
        });
    });
    draw(window, cx);
    let out = pane_middle(window, &shell, cx);
    drag_tab(window, 0, out, cx);
    let (torn_window, _) = torn(&shell, 1, cx).expect("the tab's window opened");
    draw(torn_window, cx);
    let switch = |cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            let shown = shell
                .shared
                .read(cx)
                .workspace
                .shown_checkout_tab(Win::Main);
            let to = if shown == Some((0, 0, 1)) { 2 } else { 1 };
            shell.pick_tab(0, 0, to, cx);
        });
    };
    let held = Built {
        shell: 2,
        views: 4,
        frames: 1,
    };
    let built = built_again(torn_window, cx, switch);
    ratchet(
        built,
        held,
        "a tab switch in the main window, in a torn one",
    );
}
