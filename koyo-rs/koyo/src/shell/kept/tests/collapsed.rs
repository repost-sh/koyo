//! A checkout's tabs collapsed under its branch's row in the sidebar (`docs/sidebar.md` 5): kept
//! with the window beside the tab shown, so they come back collapsed at the next launch, and
//! listed again once the person opened them.

use gpui_kit::{AppContext as _, TestAppContext};

use super::{file, launch, main_with, written};
use crate::model::PaneKind;
use crate::settings::{self, Tabs};
use crate::shell::kept::{Kept, KeptPane, KeptTree};
use crate::test_support::{click, draw, drawn, repo, select, shell_window, shell_with};

#[gpui_kit::test]
fn tabs_collapsed_in_the_sidebar_come_back_collapsed_at_the_next_launch(cx: &mut TestAppContext) {
    let root = repo("kept-collapsed", &[("README.md", "hi\n")]);
    let path = file("kept-collapsed-file", &Kept::default());
    let (window, shell) = shell_with(&[&root], cx);
    cx.update(|cx| {
        settings::update(cx, |settings| settings.tabs = Tabs::Sidebar);
        cx.set_reduce_motion(true);
    });
    launch(&shell, &path, &[&root], cx);
    select(&shell, &root, cx);
    shell.update(cx, |shell, cx| shell.new_tab(PaneKind::Chat, cx));
    draw(window, cx);
    let listed = |window, cx: &mut TestAppContext| {
        draw(window, cx);
        assert!(drawn(window, "sidebar-branch-0-0", cx).is_some(), "the branch's row");
        drawn(window, "tab-0-0-0", cx).is_some()
    };
    assert!(listed(window, cx), "under its branch's row");
    let chat = [KeptTree::Pane(KeptPane::NewChat)];
    let open = main_with(&root, 0, &chat);
    assert_eq!(written(&path, cx), open);

    click(window, "sidebar-branch-0-0", cx);
    assert!(!listed(window, cx), "collapsed");
    let mut collapsed = open.clone();
    collapsed.checkouts[0].collapsed = true;
    assert_eq!(written(&path, cx), collapsed, "kept with its tabs");

    drop(shell);
    (cx.update_window(window, |_, window, _| window.remove_window())).unwrap();
    cx.run_until_parked();
    let (window, shell) = shell_window(cx);
    launch(&shell, &path, &[&root], cx);
    select(&shell, &root, cx);
    assert!(!listed(window, cx), "collapsed as it was left");

    click(window, "sidebar-branch-0-0", cx);
    assert!(listed(window, cx), "open again");
    assert_eq!(written(&path, cx), open, "and kept open");
}
