//! **Tabs** in a test window (`docs/layout.md`, Tabs and Sidebar): every tab moving between the
//! top rail and the sidebar together, the rail going with them; a branch's tabs a step further in
//! than its row, every row as wide as the sidebar; a branch's row collapsing its tabs in the
//! sidebar and selecting it with them on the rail; ⌥↑ and ⌥↓ along the tabs where they are; a
//! pane's title in its header, cut only once there's no room for it; and the unpinned pages'
//! rows in the one scroll area with the projects, under the address bar and the pinned tiles.

use std::path::PathBuf;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Pixels, TestAppContext, point, px,
};

use crate::model::Win;
use crate::place::Seat;
use crate::model::tests::chat;
use crate::navigation::OpenSettings;
use crate::projects::read_worktrees;
use crate::settings::{self, SetTabs, Tabs};
use crate::shell::{Shared, Shell};
use crate::test_support::{
    act, click, draw, drawn, git, hover, open_page, pin, shell_on, shell_on_chat,
};
use crate::theme::TITLE_BAR_HEIGHT;

/// Whether `bounds` lie in the top rail.
fn in_rail(bounds: Bounds<Pixels>) -> bool {
    bounds.top() >= px(0.) && bounds.bottom() <= px(TITLE_BAR_HEIGHT)
}

/// Where `selector` names something in `window`, drawn again; it must be drawn.
pub(super) fn bounds(
    window: AnyWindowHandle,
    selector: &str,
    cx: &mut TestAppContext,
) -> Bounds<Pixels> {
    drawn(window, selector, cx).unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// Whether `inner` lies across `outer`'s width and within its height.
pub(super) fn within(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.right() <= outer.right()
        && inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
}

/// The one layout over a chat on its checkout, with an unpinned page and a pinned one: the window
/// and the shell.
pub(super) fn with_pages(name: &str, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    let (window, shell) = shell_on_chat(name, cx);
    let page = open_page(window, &shell, Some("https://news.example/"), cx);
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| {
            shared.loosen_tab_of(Win::Main, page, usize::MAX, cx);
        });
    });
    pin(window, &shell, &["https://maps.example/"], cx);
    (window, shell)
}

/// The folder of the first project's checkout of `branch`.
fn checkout_of(shell: &Shell, branch: &str, cx: &App) -> PathBuf {
    let units = &shell.shared.read(cx).workspace.projects[0].branches;
    let unit = units.iter().find(|unit| unit.name() == branch);
    unit.expect("the checkout").worktree.path.clone()
}

/// The one layout over a project with a worktree `feat` beside its main checkout, listed in that
/// order, the main checkout selected and motion reduced: the window, the shell, and the project's
/// folder and its two checkouts' as the workspace has them.
pub(super) fn with_feat(
    name: &str,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>, [PathBuf; 3]) {
    let (window, shell, root) = shell_on(name, cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    let folder = root.with_file_name(format!("{name}-feat"));
    let _ = std::fs::remove_dir_all(&folder);
    git(&root, &["worktree", "add", "-q", "-b", "feat", folder.to_str().unwrap()]);
    let paths = shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.show_worktrees(&root, read_worktrees(&root), cx);
        });
        let order = ["main", "feat"]
            .map(|branch| Seat::here(checkout_of(shell, branch, cx)).stand_in_id());
        let project = Seat::here(&root).stand_in_key();
        settings::update(cx, |settings| {
            settings.set_worktree_order(&project, order.to_vec());
        });
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.show_worktrees(&root, read_worktrees(&root), cx);
            shared.workspace.select_branch(by, 0, 0);
            cx.notify();
        });
        let [main, feat] = ["main", "feat"].map(|branch| checkout_of(shell, branch, cx));
        [
            (shell.shared.read(cx).workspace.projects[0].first_part().seat.path).clone(),
            main,
            feat,
        ]
    });
    draw(window, cx);
    (window, shell, paths)
}

/// With the tabs on the top rail the pinned pages, the unpinned ones, their +, the branch's tabs
/// and the Settings tab are on it, and none in the sidebar; with them in the sidebar there's no
/// rail, the sidebar's top row has the window's buttons, and it lists them all from the top: the
/// pinned tiles, the unpinned rows, the Settings tab's while it's open, New Tab's, then the
/// projects, the branch's tabs under its row.
#[gpui_kit::test]
fn the_tabs_go_into_the_sidebar_together_and_take_the_rail_away(cx: &mut TestAppContext) {
    let (window, _) = with_pages("sidebar-tabs-in-sidebar", cx);
    act(window, SetTabs(Tabs::TopRail), cx);
    let rail =["rail-pinned", "rail-unpinned-0", "rail-new-page", "tab-0-0-0", "rail-title"];
    let sidebar_only = ["sidebar-pinned", "sidebar-unpinned-0", "sidebar-new-page", "sidebar-top"];
    let on_rail = |cx: &mut TestAppContext| {
        rail.map(|selector| drawn(window, selector, cx).is_some_and(in_rail))
    };
    let in_sidebar = |cx: &mut TestAppContext| {
        sidebar_only.map(|selector| drawn(window, selector, cx).is_some())
    };
    assert_eq!(on_rail(cx), [true; 5], "{rail:?} on the rail");
    assert_eq!(in_sidebar(cx), [false; 4], "none of {sidebar_only:?}");

    act(window, SetTabs(Tabs::Sidebar), cx);
    assert_eq!(on_rail(cx), [false; 5], "no rail, nor anything on one");
    assert_eq!(in_sidebar(cx), [true; 4]);
    let sidebar = bounds(window, "sidebar", cx);
    let top = bounds(window, "sidebar-top", cx);
    assert!(top.bottom() <= sidebar.top(), "{top:?} over {sidebar:?}");
    assert!(within(bounds(window, "toggle-sidebar", cx), top), "the toggle in the top row");
    let down = [
        "sidebar-pinned",
        "sidebar-unpinned-0",
        "sidebar-new-page",
        "sidebar-project-0",
        "sidebar-branch-0-0",
        "tab-0-0-0",
    ];
    let rows = down.map(|selector| bounds(window, selector, cx));
    for (selector, row) in down.iter().zip(rows) {
        assert!(within(row, sidebar), "{selector} {row:?} in {sidebar:?}");
    }
    for pair in rows.windows(2) {
        assert!(pair[0].bottom() <= pair[1].top(), "{down:?} from the top: {rows:?}");
    }

    act(window, OpenSettings, cx);
    let rows = ["sidebar-unpinned-0", "sidebar-settings-tab", "sidebar-new-page"];
    let [loose, settings_row, new_tab] = rows.map(|selector| bounds(window, selector, cx));
    let after = loose.bottom() <= settings_row.top() && settings_row.bottom() <= new_tab.top();
    assert!(after, "the Settings tab's row after the unpinned pages', before New Tab's");
    assert!(drawn(window, "rail-settings-tab", cx).is_none(), "not on a rail");

    act(window, SetTabs(Tabs::TopRail), cx);
    assert!(drawn(window, "rail-settings-tab", cx).is_some_and(in_rail), "back on the rail");
    assert!(drawn(window, "sidebar-settings-tab", cx).is_none());
    assert_eq!(in_sidebar(cx), [false; 4], "the sidebar left with its rows alone");
}

/// New Tab's row is an unpinned page's, the next down, as wide and as tall: nothing behind it at
/// rest, and lit under the pointer as theirs are; with no page it's there alone, as wide.
#[gpui_kit::test]
fn new_tab_is_a_row_as_the_unpinned_pages_are_lit_only_under_the_pointer(cx: &mut TestAppContext) {
    let (window, shell) = with_pages("sidebar-new-tab-row", cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    act(window, SetTabs(Tabs::Sidebar), cx);
    hover(window, point(px(1000.), px(500.)), cx);
    let [page, new_tab] =
        ["sidebar-unpinned-0", "sidebar-new-page"].map(|selector| bounds(window, selector, cx));
    assert_eq!(new_tab.size, page.size);
    assert_eq!(new_tab.left(), page.left());
    assert_eq!(new_tab.top(), page.bottom() + px(super::super::rows::GAP));

    let look = cx.read(super::super::Look::of);
    let fill = |cx: &mut TestAppContext| {
        let there = super::painted(new_tab.center(), window, cx);
        there.last().map(|(fill, _)| *fill)
    };
    assert_ne!(fill(cx), Some(look.p.hover.into()), "nothing behind it at rest");
    hover(window, new_tab.center(), cx);
    assert_eq!(fill(cx), Some(look.p.hover.into()), "lit under the pointer");
    hover(window, point(px(1000.), px(500.)), cx);
    assert_ne!(fill(cx), Some(look.p.hover.into()), "nothing once the pointer is off it");

    let key = cx.read(|cx| shell.read(cx).shared.read(cx).workspace.loose(Win::Main)[0].key());
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            shell.close_apart(key, Shared::close_loose, window, cx);
        });
    })
    .unwrap();
    assert!(drawn(window, "sidebar-unpinned-0", cx).is_none(), "the page closed");
    let alone = bounds(window, "sidebar-new-page", cx);
    assert_eq!((alone.left(), alone.size), (page.left(), page.size));
}

/// With the tabs in the sidebar a branch's glyph and its tabs' icons start where its project's
/// name does, no step in, and every row, the tab shown's lit one too, is as wide as its project's:
/// the sidebar's width.
#[gpui_kit::test]
fn a_branchs_tabs_start_under_its_glyph_and_are_as_wide(cx: &mut TestAppContext) {
    let (window, _) = shell_on_chat("sidebar-tabs-indent", cx);
    act(window, SetTabs(Tabs::Sidebar), cx);
    let [project, branch, tab] =
        ["sidebar-project-0", "sidebar-branch-0-0", "tab-0-0-0"].map(|row| bounds(window, row, cx));
    for row in [branch, tab] {
        let wide = (row.left(), row.size.width);
        assert_eq!(
            wide,
            (project.left(), project.size.width),
            "{row:?} as {project:?}"
        );
    }
    let icons = [
        "sidebar-project-name-0",
        "sidebar-branch-icon-0-0",
        "tab-icon-0-0-0",
    ];
    let [name, glyph, page] = icons.map(|icon| bounds(window, icon, cx));
    assert_eq!(glyph.left(), name.left(), "{glyph:?} under {name:?}");
    assert_eq!(
        page.left(),
        glyph.left(),
        "{page:?} under {glyph:?}, no step in"
    );
}

/// With the tabs in the sidebar a branch's row collapses its tabs and brings them back, kept for
/// the next launch, and selects nothing; with them on the rail it selects the branch, and leaves
/// its tabs as they were.
#[gpui_kit::test]
fn a_branchs_row_collapses_its_tabs_in_the_sidebar_and_selects_it_on_the_rail(
    cx: &mut TestAppContext,
) {
    let (window, shell, [_, main, feat]) = with_feat("sidebar-branch-press", cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.select_branch(by, 0, 1);
            shared.workspace.push_tab(by, chat("f1"));
            shared.workspace.select_branch(by, 0, 0);
            shared.workspace.push_tab(by, chat("m1"));
            cx.notify();
        });
    });
    act(window, SetTabs(Tabs::Sidebar), cx);
    let selected = |cx: &TestAppContext| {
        cx.read(|cx| {
            (shell.read(cx).shared.read(cx).workspace.project(Win::Main))
                .map(|project| project.active_branch(Win::Main))
        })
    };
    let collapsed = |checkout: &PathBuf, cx: &TestAppContext| {
        cx.read(|cx| {
            let workspace = &shell.read(cx).shared.read(cx).workspace;
            let checkout = Seat::here(checkout);
            let (project, branch) = workspace.unit_at(&checkout).expect("the checkout");
            workspace.projects[project].branches[branch].is_collapsed()
        })
    };
    assert!(drawn(window, "tab-0-0-0", cx).is_some(), "the tab under its branch's row");

    click(window, "sidebar-branch-0-0", cx);
    assert!(collapsed(&main, cx));
    assert!(drawn(window, "tab-0-0-0", cx).is_none(), "collapsed");
    click(window, "sidebar-branch-0-1", cx);
    assert!(collapsed(&feat, cx));
    assert_eq!(selected(cx), Some(0), "the click selects nothing");
    click(window, "sidebar-branch-0-0", cx);
    assert!(!collapsed(&main, cx));
    assert!(drawn(window, "tab-0-0-0", cx).is_some(), "back");

    act(window, SetTabs(Tabs::TopRail), cx);
    click(window, "sidebar-branch-0-1", cx);
    assert_eq!(selected(cx), Some(1), "selected");
    assert!(collapsed(&feat, cx), "its tabs left as they were");
}

/// With the tabs in the sidebar the selected branch's row has nothing behind it while its tabs are
/// listed under it, the one shown lit there; collapsed, or with the tabs on the rail, it's lit.
#[gpui_kit::test]
fn the_selected_branchs_row_is_lit_only_while_its_tabs_arent_listed(cx: &mut TestAppContext) {
    let (window, shell, _) = with_feat("sidebar-branch-lit", cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.push_tab(by, chat("m1"));
            cx.notify();
        });
    });
    let pill = cx.read(super::super::Look::of).p.selected;
    let lit = |selector: &'static str, cx: &mut TestAppContext| {
        hover(window, point(px(1000.), px(500.)), cx);
        let at = bounds(window, selector, cx).center();
        super::painted(at, window, cx).last().map(|(fill, _)| *fill) == Some(pill.into())
    };
    act(window, SetTabs(Tabs::TopRail), cx);
    assert!(lit("sidebar-branch-0-0", cx), "on the rail");
    act(window, SetTabs(Tabs::Sidebar), cx);
    assert!(!lit("sidebar-branch-0-0", cx), "its tabs listed");
    assert!(lit("tab-0-0-0", cx), "the tab shown is");
    click(window, "sidebar-branch-0-0", cx);
    assert!(drawn(window, "tab-0-0-0", cx).is_none());
    assert!(lit("sidebar-branch-0-0", cx), "collapsed");
}

/// A pane's title in its header takes the room it needs beside what the pane's content shows
/// there: a chat's long title is whole while the header has room for it, and the chat's buttons
/// stay in the header after it.
#[gpui_kit::test]
fn a_panes_title_takes_the_room_its_header_has(cx: &mut TestAppContext) {
    let (window, shell) = shell_on_chat("sidebar-tabs-header-title", cx);
    let pane = shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let tab = shared.workspace.tab_shown_mut(by).expect("the chat's tab");
            let pane = tab.panes_mut().into_iter().next().expect("the chat's pane");
            pane.title = "Grouped terminals per worktree with a list beside the one shown".into();
            cx.notify();
            pane.id
        })
    });
    draw(window, cx);
    let header = bounds(window, &format!("pane-header-{pane}"), cx);
    let title = bounds(window, &format!("pane-header-title-{pane}"), cx);
    let details = bounds(window, "chat-details-toggle", cx);
    assert!(title.size.width > px(300.), "the title whole: {title:?} in {header:?}");
    assert!(title.right() <= details.left(), "{title:?} before {details:?}");
    assert!(within(details, header), "the chat's buttons in the header: {details:?}");
}
