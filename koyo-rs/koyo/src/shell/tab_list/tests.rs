use gpui_kit::{
    AnyWindowHandle, Bounds, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};

use crate::model::Win;
use crate::model::{NewPane, Pane, SplitAxis, Tab};
use crate::settings::{self, Tabs};
use crate::shell::top_rail::TAB_LEAST;
use crate::shell::{Shared, Shell};
use crate::test_support::{draw, drawn, pin, repo, select, shell_with, wheel};

/// The checkout's tabs, each by its panes' ids, and the one shown.
fn tabs(shell: &Entity<Shell>, cx: &mut TestAppContext) -> (Vec<Vec<u64>>, usize) {
    shell.read_with(cx, |shell, cx| {
        let unit = (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .expect("a checkout is selected");
        let tabs = unit.tabs().iter();
        let ids = tabs.map(|tab| tab.panes().iter().map(|pane| pane.id).collect());
        (ids.collect(), unit.shown(Win::Main).expect("a tab shown"))
    })
}

/// Where the tab at `at` is listed.
fn listed(window: AnyWindowHandle, at: usize, cx: &mut TestAppContext) -> Bounds<Pixels> {
    let selector: &'static str = Box::leak(format!("tab-0-0-{at}").into_boxed_str());
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.debug_bounds(selector).expect("the tab is listed")
}

/// Takes the tab at `from` up by its middle and lets it go at `to`.
fn drag(window: AnyWindowHandle, from: usize, to: Point<Pixels>, cx: &mut TestAppContext) {
    let none = Modifiers::default();
    let held = listed(window, from, cx).center();
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.simulate_mouse_down(held, MouseButton::Left, none);
    let nudged = held + point(px(3.), px(3.));
    vcx.simulate_mouse_move(nudged, Some(MouseButton::Left), none);
    draw(window, cx);
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.simulate_mouse_move(to, Some(MouseButton::Left), none);
    draw(window, cx);
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.simulate_mouse_up(to, MouseButton::Left, none);
    draw(window, cx);
}

/// With the tabs where `tabs` puts them, a tab held over the middle of another joins it on the
/// side the pointer's on, and one held past the edge of another moves past it.
fn tabs_join_and_reorder(tabs_in: Tabs, cx: &mut TestAppContext) {
    let root = repo(&format!("tab-list-{tabs_in:?}"), &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    cx.update(|cx| {
        settings::update(cx, |settings| settings.tabs = tabs_in);
        cx.set_reduce_motion(true);
    });
    select(&shell, &root, cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(by, NewPane::Chat);
            let terminal = Tab::Single(crate::test_support::terminal_pane("term_1"));
            shared.workspace.push_tab(by, terminal);
            shared.workspace.new_tab(by, NewPane::Chat);
            cx.notify();
        });
    });
    draw(window, cx);
    let (before, _) = tabs(&shell, cx);
    let [a, b, c] = [before[0][0], before[1][0], before[2][0]];

    let onto = listed(window, 1, cx);
    let right = onto.center() + point(onto.size.width * 0.1, px(0.));
    drag(window, 0, right, cx);
    assert_eq!(
        tabs(&shell, cx),
        (vec![vec![b, a], vec![c]], 0),
        "{tabs_in:?}"
    );
    shell.read_with(cx, |shell, cx| {
        let tab = &(shell.shared.read(cx).workspace)
            .branch(shell.win)
            .unwrap()
            .tabs()[0];
        assert!(matches!(tab, Tab::Split(split) if split.axis == SplitAxis::Row));
    });

    let first = listed(window, 0, cx);
    drag(window, 1, first.origin + point(px(2.), px(2.)), cx);
    assert_eq!(
        tabs(&shell, cx),
        (vec![vec![c], vec![b, a]], 0),
        "{tabs_in:?}"
    );
}

#[gpui_kit::test]
fn top_rail_tabs_join_and_reorder_by_dragging(cx: &mut TestAppContext) {
    tabs_join_and_reorder(Tabs::TopRail, cx);
}

#[gpui_kit::test]
fn sidebar_tabs_join_and_reorder_by_dragging(cx: &mut TestAppContext) {
    tabs_join_and_reorder(Tabs::Sidebar, cx);
}

/// However many tabs a checkout has, the top rail narrows them to fit, none over the next, down
/// to half their widest, and past that a wheel over them scrolls them along to the last and its +
/// button. The pinned pages stay where they are before them, the window's buttons before those,
/// and the rail keeps empty glass to move the window by.
#[gpui_kit::test]
fn the_rail_narrows_its_tabs_then_scrolls_them_along(cx: &mut TestAppContext) {
    let root = repo("tab-list-scrolling", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    cx.update(|cx| settings::update(cx, |settings| settings.tabs = Tabs::TopRail));
    select(&shell, &root, cx);
    pin(window, &shell, &["https://mail.example.com/"], cx);
    let toggle = drawn(window, "toggle-sidebar", cx).expect("the sidebar's toggle");
    for count in [8, 40] {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                let shown = |shared: &Shared| {
                    (shared.workspace.branch(by)).map_or(0, |unit| unit.tabs().len())
                };
                while shown(shared) < count {
                    shared.workspace.new_tab(by, NewPane::Chat);
                }
                cx.notify();
            });
        });
        let empty = drawn(window, "rail-title", cx).expect("the rail's empty glass");
        assert!(
            empty.size.width >= px(96.),
            "with {count} tabs the rail keeps {:?} to move the window by",
            empty.size.width
        );
        assert_eq!(
            drawn(window, "toggle-sidebar", cx),
            Some(toggle),
            "with {count} tabs the sidebar's toggle moved"
        );
        let strip = drawn(window, "rail-strip", cx).expect("the rail's strip");
        let pill = drawn(window, "rail-pinned", cx).expect("the pinned pages' pill");
        wheel(window, strip.center(), point(px(0.), px(-100_000.)), cx);
        assert_eq!(
            drawn(window, "rail-pinned", cx),
            Some(pill),
            "with {count} tabs scrolled, the pinned pages' pill moved"
        );
        assert!(pill.right() <= strip.left(), "with {count} tabs the pill is under the strip");
        let tabs: Vec<_> = (0..count).map(|at| listed(window, at, cx)).collect();
        for (at, tab) in tabs.iter().enumerate() {
            assert!(
                tab.size.width >= px(TAB_LEAST),
                "with {count} tabs tab {at} is {:?} across",
                tab.size.width
            );
        }
        for (at, pair) in tabs.windows(2).enumerate() {
            assert!(
                pair[0].right() <= pair[1].left(),
                "with {count} tabs tab {at} ends at {:?}, past the next's start at {:?}",
                pair[0].right(),
                pair[1].left()
            );
        }
        let button = drawn(window, "new-tab-button", cx).expect("the + button is shown");
        assert!(
            tabs[count - 1].right() <= button.left() && button.right() <= strip.right(),
            "with {count} tabs scrolled to their end, the + button at {button:?} isn't in the strip at {strip:?}"
        );
        if count == 40 {
            assert_eq!(tabs[0].size.width, px(TAB_LEAST), "they narrow to half their widest");
            assert!(tabs[0].left() < strip.left(), "scrolled, the first is out of sight");
        }
    }
}

#[test]
fn a_chat_shows_claudes_logo_as_a_page_shows_its_own() {
    let face = |pane: Pane| pane.favicon().is_some();
    let chat = face(Pane::new(NewPane::Chat).unwrap());
    let terminal = face(crate::test_support::terminal_pane("term_1"));
    assert!(chat, "Claude's logo");
    assert!(!terminal, "its kind's icon");
}
