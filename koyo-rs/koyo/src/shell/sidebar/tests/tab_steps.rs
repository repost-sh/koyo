//! ⌥↑ and ⌥↓ go along the tabs wherever they are, in the sidebar's rows or on the top rail, past
//! a collapsed worktree's and through the pinned and the loose pages.

use super::tab_places::with_feat;
use crate::model::Win;
use crate::model::tests::chat;
use crate::place::Seat;
use crate::settings::{self, SetTabs, Tabs};
use crate::shell::Shell;
use crate::shell::spaces::{NextTab, PreviousTab};
use crate::test_support::{act, draw, open_page};
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};

/// What the panes show: "loose" for an unpinned page, else the title of the branch's tab.
fn shown(shell: &Entity<Shell>, cx: &TestAppContext) -> String {
    cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        if workspace.loose_shown(Win::Main).is_some() {
            return "loose".into();
        }
        let tab =
            (workspace.shown_checkout_tab(Win::Main)).and_then(|_| workspace.tab_shown(Win::Main));
        tab.map_or_else(String::new, |tab| tab.first().title.to_string())
    })
}

/// ⌥↓ if `down`, else ⌥↑: what the panes show after.
fn step(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    down: bool,
    cx: &mut TestAppContext,
) -> String {
    if down {
        act(window, NextTab, cx);
    } else {
        act(window, PreviousTab, cx);
    }
    shown(shell, cx)
}

/// ⌥↑ and ⌥↓ follow the tabs: along the rail, the unpinned page and the selected branch's tabs;
/// down the sidebar, the unpinned page and every branch's tabs in the order they're listed, the
/// next branch's selected as its tab shows, a collapsed branch's and a folded project's passed
/// over. Past either end they show nothing else.
#[gpui_kit::test]
fn option_up_and_down_go_along_the_tabs_where_they_are(cx: &mut TestAppContext) {
    let (window, shell, [project, ..]) = with_feat("sidebar-tab-steps", cx);
    act(window, SetTabs(Tabs::TopRail), cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            for (branch, title) in [(0, "m1"), (1, "f1")] {
                shared.workspace.select_branch(by, 0, branch);
                shared.workspace.push_tab(by, chat(title));
            }
            shared.workspace.select_tab(by, 0, 0, 0);
            cx.notify();
        });
    });
    let page = open_page(window, &shell, Some("https://example.com/loose"), cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.loosen_tab_of(Win::Main, page, 0, cx);
            shared.workspace.select_tab(by, 0, 0, 0);
            cx.notify();
        });
    });
    draw(window, cx);
    assert_eq!(shown(&shell, cx), "m1");
    let go = |down, cx: &mut TestAppContext| step(window, &shell, down, cx);

    let rail = [false, true, true].map(|down| go(down, cx));
    assert_eq!(
        rail,
        ["loose", "m1", "m1"],
        "the rail has the selected branch's alone"
    );

    act(window, SetTabs(Tabs::Sidebar), cx);
    assert_eq!(go(true, cx), "f1", "on to the next branch's tab");
    let branch = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .project(Win::Main)
            .map(|it| it.active_branch(Win::Main))
    });
    assert_eq!(branch, Some(1), "its branch selected");
    let sidebar = [true, false, false, false].map(|down| go(down, cx));
    assert_eq!(
        sidebar,
        ["f1", "m1", "loose", "loose"],
        "down the sidebar's rows"
    );

    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            assert!(shared.workspace.projects[0].branches[0].toggle_collapsed());
            cx.notify();
        });
    });
    draw(window, cx);
    assert_eq!(go(true, cx), "f1", "past the collapsed branch's");
    let project = Seat::here(project).stand_in_key();
    cx.update(|cx| settings::update(cx, |settings| settings.toggle_folded(&project)));
    draw(window, cx);
    let folded = [false, true].map(|down| go(down, cx));
    assert_eq!(
        folded,
        ["loose", "loose"],
        "nothing of the folded project's"
    );
}
