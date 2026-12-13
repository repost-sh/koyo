//! A loose page torn off: dragged out of its row, it opens in a window that lists it alone and no
//! project; the main window lists it dimmed and shows in its place that it's open in another
//! window, and it comes back, by "Restore to This Window" or as its window closes.

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext, VisualTestContext};

use super::{close, hold, let_go, pane_middle, restore, torn, two_tabs};
use crate::model::tests::loose;
use crate::model::{Front, Win};
use crate::shell::Shell;
use crate::test_support::{draw, drawn};

/// Adds loose pages at `addresses` to the main window, the first shown: their keys.
fn pages(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    addresses: &[&str],
    cx: &mut TestAppContext,
) -> Vec<u64> {
    let keys = shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            let keys = (addresses.iter().enumerate()).map(|(at, address)| {
                let page = loose(address);
                let key = page.key();
                shared
                    .workspace
                    .add_loose(Win::Main, page, usize::MAX, at == 0);
                key
            });
            let keys = keys.collect();
            cx.notify();
            keys
        })
    });
    draw(window, cx);
    keys
}

/// The window holding the loose page known by `key`.
fn holder(shell: &Entity<Shell>, key: u64, cx: &TestAppContext) -> Option<Win> {
    cx.read(|cx| shell.read(cx).shared.read(cx).workspace.loose_holder(key))
}

#[gpui_kit::test]
fn a_loose_page_dragged_out_opens_in_a_window_of_its_own_and_comes_back(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-loose", cx);
    let keys = pages(
        window,
        &shell,
        &["https://a.example/", "https://b.example/"],
        cx,
    );
    let out = pane_middle(window, &shell, cx);
    hold(window, "sidebar-unpinned-0", out, cx);
    let_go(window, out, cx);
    let (torn_window, _) = torn(&shell, 1, cx).expect("the page's window opened");
    draw(torn_window, cx);
    assert_eq!(holder(&shell, keys[0], cx), Some(Win::Torn(1)));
    let (project, listed, front) = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let listed: Vec<u64> = (workspace.loose(Win::Torn(1)).iter())
            .map(|page| page.key())
            .collect();
        let front = workspace.front(Win::Torn(1)).and_then(Front::loose);
        let project = workspace.torn_window(1).map(|torn| torn.project.clone());
        (project, listed, front)
    });
    assert_eq!(
        (project, listed, front),
        (Some(None), vec![keys[0]], Some(0)),
        "it lists the page alone and shows it"
    );
    assert!(
        drawn(torn_window, "sidebar-unpinned-0", cx).is_some()
            && drawn(torn_window, "sidebar-add-project", cx).is_none()
            && drawn(torn_window, "sidebar-project-0", cx).is_none(),
        "its sidebar lists the page, and no project"
    );
    assert!(
        drawn(window, "sidebar-unpinned-away-0", cx).is_some()
            && drawn(window, "sidebar-unpinned-1", cx).is_some(),
        "the main window lists it dimmed, the other as it was"
    );
    assert!(
        drawn(window, "open-elsewhere-restore", cx).is_some(),
        "and shows in its place that it's open in another window"
    );

    let key = keys[0];
    restore(
        window,
        &shell,
        |shell, window, cx| shell.restore_loose(key, window, cx),
        cx,
    );
    draw(window, cx);
    assert!(
        torn(&shell, 1, cx).is_none(),
        "its window closed, holding nothing"
    );
    assert_eq!(holder(&shell, key, cx), Some(Win::Main));
    assert!(
        drawn(window, "sidebar-unpinned-0", cx).is_some(),
        "the main window's again"
    );

    hold(window, "sidebar-unpinned-1", out, cx);
    let_go(window, out, cx);
    let (second, _) = torn(&shell, 2, cx).expect("the other's window opened");
    assert_eq!(holder(&shell, keys[1], cx), Some(Win::Torn(2)));
    assert!(VisualTestContext::from_window(second, cx).simulate_close());
    close(second, cx);
    assert_eq!(
        holder(&shell, keys[1], cx),
        Some(Win::Main),
        "given back as its window closed"
    );
}
