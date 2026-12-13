//! A notification of a chat clicked shows the chat in the window holding its tab, whichever
//! windows opened and closed before, and in the main window once that tab is back there.

use gpui_kit::{TestAppContext, VisualTestContext};
use koyo_agent::protocol::ids::ThreadId;

use super::{close, drag_tab, pane_middle, shown, torn, two_tabs};
use crate::model::Win;
use crate::native::notifications;

#[gpui_kit::test]
fn a_chat_clicked_shows_in_the_window_holding_its_tab(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-notified", cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            let unit = &shared.workspace.projects[0].branches[0];
            let pane = unit.tabs()[0].first().id;
            shared.workspace.set_chat(pane, ThreadId("clicked".into()));
            cx.notify();
        });
    });
    let out = pane_middle(window, &shell, cx);
    drag_tab(window, 0, out, cx);
    let (torn_window, _) = torn(&shell, 1, cx).expect("the tab's window opened");
    let click = |cx: &mut TestAppContext| {
        let name = notifications::chat("clicked");
        cx.update(|cx| crate::notification_clicked(&name, cx));
        cx.run_until_parked();
    };

    click(cx);
    assert_eq!(
        shown(&shell, Win::Torn(1), cx).0,
        Some((0, 0, 0)),
        "shown where it's held"
    );
    assert_eq!(
        shown(&shell, Win::Main, cx),
        (Some((0, 0, 1)), None),
        "the main window shows what it did"
    );

    assert!(VisualTestContext::from_window(torn_window, cx).simulate_close());
    close(torn_window, cx);
    click(cx);
    assert_eq!(
        shown(&shell, Win::Main, cx),
        (Some((0, 0, 0)), None),
        "back in the main window, it's shown there"
    );
}
