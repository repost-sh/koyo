use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};

use crate::model::{NewPane, Win};
use crate::projects::read_worktrees;
use crate::shell::Shell;
use crate::test_support::{draw, drawn, git, press, repo, select, shell_with};

/// The shell over a checkout of its own with two chat tabs, the second shown, motion reduced:
/// the window and the shell.
fn two_tabs(name: &str, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    let root = repo(name, &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    select(&shell, &root, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(Win::Main, NewPane::Chat);
            shared.workspace.new_tab(Win::Main, NewPane::Chat);
            cx.notify();
        });
    });
    draw(window, cx);
    (window, shell)
}

/// The middle of the pane the main window shows: where a tab let go is torn off, its sides
/// splitting the pane.
fn pane_middle(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    cx: &mut TestAppContext,
) -> Point<Pixels> {
    pane_middle_of(window, shell, Win::Main, cx)
}

/// The middle of the pane window `by`, drawn in `window`, shows.
fn pane_middle_of(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    by: Win,
    cx: &mut TestAppContext,
) -> Point<Pixels> {
    let shown = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        workspace.tab_shown(by).map(|tab| tab.first().id)
    });
    let pane = shown.expect("a tab is shown");
    drawn(window, format!("pane-{pane}"), cx)
        .expect("its pane is drawn")
        .center()
}

/// Takes the tab at `tab` of the checkout listed first up by its middle, and lets it go at `to`.
fn drag_tab(window: AnyWindowHandle, tab: usize, to: Point<Pixels>, cx: &mut TestAppContext) {
    hold_tab(window, tab, to, cx);
    let_go(window, to, cx);
}

/// Takes the tab at `tab` of the checkout listed first up by its middle, and holds it at `to`.
fn hold_tab(window: AnyWindowHandle, tab: usize, to: Point<Pixels>, cx: &mut TestAppContext) {
    hold(window, &format!("tab-0-0-{tab}"), to, cx);
}

/// Takes what's drawn as `row` up by its middle, and holds it at `to`.
fn hold(window: AnyWindowHandle, row: &str, to: Point<Pixels>, cx: &mut TestAppContext) {
    let none = Modifiers::default();
    let held = drawn(window, row, cx).expect("it's listed").center();
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.simulate_mouse_down(held, MouseButton::Left, none);
    vcx.simulate_mouse_move(held + point(px(3.), px(3.)), Some(MouseButton::Left), none);
    draw(window, cx);
    for _ in 0..2 {
        let mut vcx = VisualTestContext::from_window(window, cx);
        vcx.simulate_mouse_move(to, Some(MouseButton::Left), none);
        draw(window, cx);
    }
}

/// Lets go of what's in hand at `to`.
fn let_go(window: AnyWindowHandle, to: Point<Pixels>, cx: &mut TestAppContext) {
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.simulate_mouse_up(to, MouseButton::Left, none());
    draw(window, cx);
}

fn none() -> Modifiers {
    Modifiers::default()
}

/// Has `shell`, the main window's in `window`, bring something back as `back` says, as its
/// window's click does.
fn restore(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    back: impl FnOnce(&mut Shell, &mut gpui_kit::Window, &mut gpui_kit::Context<Shell>),
    cx: &mut TestAppContext,
) {
    let _ = cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| back(shell, window, cx));
    });
}

/// Takes `window` off the screen, as macOS does once it may close.
fn close(window: AnyWindowHandle, cx: &mut TestAppContext) {
    let _ = cx.update_window(window, |_, window, _| window.remove_window());
    cx.run_until_parked();
}

/// The window torn off with `number`, while it's open, and its shell.
fn torn(
    shell: &Entity<Shell>,
    number: u64,
    cx: &mut TestAppContext,
) -> Option<(AnyWindowHandle, Entity<Shell>)> {
    let (handle, torn) =
        cx.update(|cx| shell.read(cx).shared.read(cx).window(Win::Torn(number)))?;
    Some((handle, torn.upgrade()?))
}

/// Where the tab window `by` shows is, and where the main window shows a tab that's elsewhere.
/// A tab's place, as `(project, branch, tab)`.
type At = (usize, usize, usize);

fn shown(shell: &Entity<Shell>, by: Win, cx: &mut TestAppContext) -> (Option<At>, Option<At>) {
    cx.update(|cx| {
        let shared = shell.read(cx).shared.read(cx);
        (
            shared.workspace.shown_checkout_tab(by),
            shared
                .shown_elsewhere(Win::Main)
                .map(|elsewhere| elsewhere.at),
        )
    })
}

#[gpui_kit::test]
fn a_tab_dragged_out_of_the_sidebar_opens_in_a_window_and_comes_back(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-dragged", cx);
    let out = pane_middle(window, &shell, cx);
    hold_tab(window, 0, out, cx);
    assert!(
        drawn(window, "tab-0-0-0", cx).is_none() && drawn(window, "tab-0-0-1", cx).is_some(),
        "held where it's torn off, its row shows it gone, the other as it was"
    );
    let_go(window, out, cx);
    let (torn_window, torn_shell) = torn(&shell, 1, cx).expect("the tab's window opened");
    draw(torn_window, cx);
    assert_eq!(torn_shell.read_with(cx, |shell, _| shell.win), Win::Torn(1));
    assert_eq!(
        shown(&shell, Win::Torn(1), cx).0,
        Some((0, 0, 0)),
        "it shows the tab"
    );
    let lists = |tab| {
        cx.update(|cx| {
            let shared = shell.read(cx).shared.read(cx);
            shared
                .workspace
                .lists(Win::Torn(1), crate::model::Spot::Checkout(0, 0, tab))
        })
    };
    assert!(lists(0) && !lists(1), "it lists the tab torn off alone");
    let elsewhere = cx.update(|cx| {
        shell
            .read(cx)
            .shared
            .read(cx)
            .project_elsewhere(Win::Torn(1))
    });
    assert_eq!(
        elsewhere, None,
        "its project is its own, the main window holding it"
    );
    assert!(
        drawn(torn_window, "sidebar-project-away-0", cx).is_none()
            && drawn(torn_window, "sidebar-project-0", cx).is_some(),
        "listed as a project, not dimmed"
    );

    shell.update(cx, |shell, cx| shell.pick_tab(0, 0, 0, cx));
    draw(window, cx);
    assert_eq!(
        shown(&shell, Win::Main, cx),
        (Some((0, 0, 0)), Some((0, 0, 0))),
        "open elsewhere"
    );

    restore(
        window,
        &shell,
        |shell, window, cx| shell.restore_tab((0, 0, 0), window, cx),
        cx,
    );
    draw(window, cx);
    assert!(
        torn(&shell, 1, cx).is_none(),
        "its window closed, holding nothing"
    );
    assert_eq!(
        shown(&shell, Win::Main, cx),
        (Some((0, 0, 0)), None),
        "back here"
    );
    assert!(
        drawn(window, "tab-0-0-0", cx).is_some(),
        "its row a row again"
    );
}

#[gpui_kit::test]
fn a_tab_brought_back_before_its_window_opened_opens_none(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-before-open", cx);
    let out = pane_middle(window, &shell, cx);
    let _ = cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            let tear = |workspace: &mut crate::model::Workspace, by: Win| {
                workspace.tear_tab(by, (0, 0, 0))
            };
            shell.tear_off(tear, out, window, cx);
            shell.shared.update(cx, |shared, cx| {
                shared.workspace.restore_tab_to(Win::Main, (0, 0, 0));
                cx.notify();
            });
        });
    });
    cx.run_until_parked();
    assert!(torn(&shell, 1, cx).is_none());
    assert_eq!(cx.update(|cx| cx.windows().len()), 1, "no window opened");
}

#[gpui_kit::test]
fn a_tab_let_go_in_the_sidebar_stays_in_the_window(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-kept", cx);
    let below = drawn(window, "tab-0-0-1", cx)
        .expect("the tab is listed")
        .center();
    drag_tab(window, 0, below + point(px(0.), px(12.)), cx);
    assert!(torn(&shell, 1, cx).is_none(), "no window opened");
}

#[gpui_kit::test]
fn escape_while_a_tab_is_held_out_puts_it_back(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-escape", cx);
    let out = pane_middle(window, &shell, cx);
    hold_tab(window, 0, out, cx);
    assert!(drawn(window, "tab-0-0-0", cx).is_none(), "held out");
    press(window, "escape", cx);
    draw(window, cx);
    assert!(
        !cx.update(|cx| cx.has_active_drag()),
        "nothing's in hand any more"
    );
    assert!(drawn(window, "tab-0-0-0", cx).is_some(), "its row is back");
    let_go(window, out, cx);
    assert!(
        torn(&shell, 1, cx).is_none(),
        "let go after, no window opened"
    );
    assert_eq!(
        shown(&shell, Win::Main, cx),
        (Some((0, 0, 1)), None),
        "the window shows what it did"
    );
}

#[gpui_kit::test]
fn closing_a_torn_window_gives_its_tabs_back_where_they_were(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-closed", cx);
    let out = pane_middle(window, &shell, cx);
    drag_tab(window, 1, out, cx);
    let (torn_window, torn_shell) = torn(&shell, 1, cx).expect("the tab's window opened");
    torn_shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(Win::Torn(1), NewPane::Chat);
            cx.notify();
        });
    });
    draw(torn_window, cx);
    assert!(
        VisualTestContext::from_window(torn_window, cx).simulate_close(),
        "it closes"
    );
    close(torn_window, cx);
    draw(window, cx);
    assert!(torn(&shell, 1, cx).is_none());
    let held = cx.update(|cx| {
        let shared = shell.read(cx).shared.read(cx);
        (shared
            .workspace
            .branch(Win::Main)
            .map(|unit| unit.holders().to_vec()))
        .unwrap_or_default()
    });
    assert_eq!(
        held,
        [Win::Main; 3],
        "every tab is the main window's again, the new one too"
    );
    assert!(
        drawn(window, "tab-0-0-1", cx).is_some(),
        "the tab torn off is a row again, nothing else moved"
    );
}

/// Takes the row of the project listed first up by its middle, and lets it go at `to`.
fn drag_project(window: AnyWindowHandle, to: Point<Pixels>, cx: &mut TestAppContext) {
    drag_row(window, "sidebar-project-0", to, cx);
}

/// Takes the sidebar's row `row` up by its middle, and lets it go at `to`.
fn drag_row(window: AnyWindowHandle, row: &str, to: Point<Pixels>, cx: &mut TestAppContext) {
    let none = Modifiers::default();
    let held = drawn(window, row, cx).expect("the row is listed").center();
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.simulate_mouse_down(held, MouseButton::Left, none);
    vcx.simulate_mouse_move(held + point(px(3.), px(3.)), Some(MouseButton::Left), none);
    draw(window, cx);
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.simulate_mouse_move(to, Some(MouseButton::Left), none);
    draw(window, cx);
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.simulate_mouse_up(to, MouseButton::Left, none);
    draw(window, cx);
}

#[gpui_kit::test]
fn a_project_dragged_out_of_the_sidebar_opens_in_a_window_and_comes_back(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-project", cx);
    drag_project(window, point(px(900.), px(480.)), cx);
    let (torn_window, _) = torn(&shell, 1, cx).expect("the project's window opened");
    draw(torn_window, cx);
    let held = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let shared = shell.read(cx).shared.read(cx);
            let tabs = shared.workspace.projects[0].branches[0].holders().to_vec();
            let elsewhere = shared
                .project_elsewhere(Win::Main)
                .map(|elsewhere| elsewhere.at);
            (shared.workspace.project_holder(0), tabs, elsewhere)
        })
    };
    let (project, tabs, elsewhere) = held(cx);
    assert_eq!(project, Win::Torn(1), "the window holds the project");
    assert_eq!(tabs, [Win::Torn(1); 2], "and every tab on it");
    assert_eq!(elsewhere, Some(0), "the main window shows it's open there");
    assert!(
        drawn(window, "sidebar-project-away-0", cx).is_some(),
        "dimmed in the sidebar"
    );

    restore(
        window,
        &shell,
        |shell, window, cx| shell.restore_project(0, window, cx),
        cx,
    );
    draw(window, cx);
    assert!(torn(&shell, 1, cx).is_none(), "its window closed");
    let (project, tabs, elsewhere) = held(cx);
    assert_eq!(
        (project, tabs, elsewhere),
        (Win::Main, vec![Win::Main; 2], None),
        "back here"
    );
    assert!(
        drawn(window, "sidebar-project-away-0", cx).is_none()
            && drawn(window, "sidebar-project-0", cx).is_some(),
        "its row a project's again, nothing else moved"
    );
}

#[gpui_kit::test]
fn a_project_let_go_in_the_sidebar_stays_where_it_was(cx: &mut TestAppContext) {
    let (window, shell) = two_tabs("torn-project-kept", cx);
    let at = drawn(window, "sidebar-project-0", cx)
        .expect("the project is listed")
        .center();
    drag_project(window, at + point(px(0.), px(40.)), cx);
    assert!(torn(&shell, 1, cx).is_none(), "no window opened");
}

#[gpui_kit::test]
fn the_main_window_closed_while_a_torn_one_is_open_opens_again_onto_the_same_tabs(
    cx: &mut TestAppContext,
) {
    let (window, shell) = two_tabs("torn-main-closed", cx);
    let out = pane_middle(window, &shell, cx);
    drag_tab(window, 0, out, cx);
    let (torn_window, _) = torn(&shell, 1, cx).expect("the tab's window opened");
    let shared = shell.read_with(cx, |shell, _| shell.shared.entity_id());
    let closed = VisualTestContext::from_window(window, cx).simulate_close();
    close(window, cx);
    assert!(
        closed,
        "it closes at once: another window is open, and nothing stops"
    );
    draw(torn_window, cx);
    cx.update(|cx| crate::reopen_main_window(cx, |opened, _| assert!(opened.is_ok())));
    cx.run_until_parked();
    let (_, main) = cx
        .update(|cx| crate::control::main_shell(cx))
        .expect("open again");
    let again = main.read_with(cx, |shell, _| shell.shared.entity_id());
    assert_eq!(again, shared, "onto what was open, not the window's file");
}

/// The shell of [`two_tabs`], a worktree `feat` listed after the main checkout.
fn with_worktree(name: &str, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    let (window, shell) = two_tabs(name, cx);
    let root = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace.projects[0])
            .first_part()
            .seat
            .path
            .clone()
    });
    let folder = root.with_file_name(format!("{name}-feat"));
    let _ = std::fs::remove_dir_all(&folder);
    let added = folder.to_str().expect("a folder in words");
    git(&root, &["worktree", "add", "-q", "-b", "feat", added]);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.show_worktrees(&root, read_worktrees(&root), cx);
        });
    });
    draw(window, cx);
    (window, shell)
}

#[gpui_kit::test]
fn a_worktree_dragged_out_of_the_sidebar_opens_in_a_window_and_comes_back(cx: &mut TestAppContext) {
    let (window, shell) = with_worktree("torn-worktree", cx);
    let out = pane_middle(window, &shell, cx);
    drag_row(window, "sidebar-branch-0-1", out, cx);
    let (torn_window, _) = torn(&shell, 1, cx).expect("the worktree's window opened");
    draw(torn_window, cx);
    let held = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let shared = shell.read(cx).shared.read(cx);
            (
                shared.workspace.unit_holder(0, 1),
                shared.workspace.selected_checkout(Win::Torn(1)),
            )
        })
    };
    assert_eq!(
        held(cx),
        (Win::Torn(1), Some((0, 1))),
        "the window holds it"
    );
    assert!(
        drawn(torn_window, "sidebar-branch-0-1", cx).is_some()
            && drawn(torn_window, "sidebar-branch-0-0", cx).is_none(),
        "and lists it alone"
    );
    assert!(
        drawn(window, "sidebar-branch-away-0-1", cx).is_some(),
        "dimmed in the main window's sidebar"
    );

    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.select_branch(Win::Main, 0, 1);
            cx.notify();
        });
    });
    draw(window, cx);
    assert!(
        drawn(window, "open-elsewhere-go", cx).is_some(),
        "picked, it's open elsewhere"
    );

    restore(
        window,
        &shell,
        |shell, window, cx| shell.restore_worktree((0, 1), window, cx),
        cx,
    );
    draw(window, cx);
    assert!(torn(&shell, 1, cx).is_none(), "its window closed");
    assert_eq!(held(cx).0, Win::Main, "back here");
    assert!(
        drawn(window, "sidebar-branch-away-0-1", cx).is_none()
            && drawn(window, "sidebar-branch-0-1", cx).is_some(),
        "its row a worktree's again"
    );
}

mod budget;
mod leaving;
mod loose;
mod nested;
mod notified;
mod shown;
