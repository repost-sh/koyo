use std::path::Path;

use gpui_kit::{
    AnyWindowHandle, CursorStyle, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{ContainerState, Head, Listing, Worktree};

use super::ToggleEnvironment;
use crate::model::{Pane, Tab, Win, Workspace};
use crate::place::{HostId, Seat};
use crate::projects::WorktreeRead;
use crate::settings;
use crate::shell::Shell;
use crate::test_support::{
    GRAB, act, center_of, cursor_at, drag, draw, drawn, open_page, pin, repo, select,
    shell_with,
};
use crate::theme;
use crate::workspace_service::stand_in::{checkout, main_checkout};

/// The width the Environment panel is set to.
fn environment_width(cx: &TestAppContext) -> f32 {
    cx.read(|cx| settings::get(cx).environment_width)
}

/// A window over a checkout here and a project on a server whose worktrees `made` are in Cloud,
/// each setting the project's environment up, the first selected with a tab of its own: the
/// window, the shell, and where each worktree is.
fn cloud(
    name: &str,
    made: &[&str],
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>, Vec<Seat>) {
    let root = repo(name, &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    cx.update(|cx| settings::update(cx, |settings| settings.tabs = settings::Tabs::TopRail));
    select(&shell, &root, cx);
    let project = Seat {
        host: HostId::Member(DeviceId::from_bytes([2; 32])),
        path: format!("/var/lib/koyo/projects/{name}").into(),
    };
    let made: Vec<Worktree> = (made.iter())
        .map(|folder| Worktree {
            container: Some(ContainerState::Running),
            ..checkout(
                Path::new(&format!("/var/lib/koyo/work/{folder}")),
                Head::Branch("koyo/environment".into()),
                false,
            )
        })
        .collect();
    let seats = shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let key = project.stand_in_key();
            shared.workspace.hold_project(&key, name.into(), project.clone());
            let mut worktrees = vec![main_checkout(&project.path)];
            worktrees.extend(made.iter().cloned());
            let listing = Listing {
                worktrees,
                user: None,
            };
            let read = WorktreeRead::of(WorktreeRead::number(), Ok(listing));
            shared.show_worktrees_on(&project, read, cx);
            assert!(shared.workspace.select_worktree(by, &made[0].id));
            (shared.workspace).push_tab(by, Tab::Single(Pane::of(crate::model::Content::Launcher)));
            cx.notify();
            let seat = |worktree: &Worktree| {
                let (project, branch) = shared.workspace.unit_of(&worktree.id).expect("listed");
                shared.workspace.projects[project].branches[branch].seat()
            };
            made.iter().map(seat).collect()
        })
    });
    draw(window, cx);
    (window, shell, seats)
}

/// Selects the worktree at `seat`.
fn select_seat(shell: &Entity<Shell>, seat: &Seat, cx: &mut TestAppContext) {
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let (project, branch) = shared.workspace.unit_at(seat).expect("listed");
            shared.workspace.select_branch(by, project, branch);
            cx.notify();
        });
    });
    cx.run_until_parked();
}

/// Whether the selected worktree's panel is open.
fn shows(shell: &Entity<Shell>, cx: &TestAppContext) -> bool {
    cx.read(|cx| shell.read(cx).environment_panel_open(cx))
}

/// Each worktree keeps whether its panel's open: going to another finds that one's as it was
/// left, closed until it's opened there; a checkout here has none; and coming back finds the
/// first's.
#[gpui_kit::test]
fn each_worktree_keeps_whether_its_panel_is_open(cx: &mut TestAppContext) {
    let (window, shell, seats) = cloud("right-panel-side", &["side-one", "side-two"], cx);
    act(window, ToggleEnvironment, cx);
    assert!(shows(&shell, cx));

    select_seat(&shell, &seats[1], cx);
    assert!(!shows(&shell, cx), "the other worktree's panel is closed");
    act(window, ToggleEnvironment, cx);
    assert!(shows(&shell, cx));

    select_seat(&shell, &seats[0], cx);
    assert!(shows(&shell, cx), "the first's as it was left");
    act(window, ToggleEnvironment, cx);
    select_seat(&shell, &seats[1], cx);
    assert!(shows(&shell, cx), "closing one leaves the other's");

    let here = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        workspace.projects.iter().find_map(|project| project.here().cloned())
    });
    select_seat(&shell, &here.expect("the checkout here"), cx);
    act(window, ToggleEnvironment, cx);
    assert!(!shows(&shell, cx), "a checkout here has no Environment panel");
}

/// Drags what's at `from` `by` across, in steps, and lets go only once `between` has looked at
/// the drag under way. The edge goes where the pointer is, so it moves as far as the pointer
/// give or take where on the handle it was grabbed.
fn drag_and_look(
    from: Point<Pixels>,
    by: f32,
    cx: &mut VisualTestContext,
    between: impl FnOnce(&mut VisualTestContext),
) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    let to = |step: f32| point(from.x + px(by * step / 10.), from.y);
    for step in 1..=10 {
        cx.simulate_mouse_move(to(step as f32), MouseButton::Left, Modifiers::none());
    }
    between(cx);
    cx.simulate_mouse_up(to(10.), MouseButton::Left, Modifiers::none());
}

#[gpui_kit::test]
#[expect(
    clippy::float_cmp,
    reason = "a width not saved is the one read before, not near it"
)]
fn a_dragged_edge_moves_as_it_goes_and_is_saved_once_let_go(cx: &mut TestAppContext) {
    let (window, _, _) = cloud("right-panel-drag", &["drag"], cx);
    act(window, ToggleEnvironment, cx);
    let cx = &mut VisualTestContext::from_window(window, cx);
    let set = environment_width(cx);
    let edge = |selector, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector).unwrap().center().x.as_f32()
    };
    let before = edge("environment-resize", cx);
    let from = cx.debug_bounds("environment-resize").unwrap().center();
    drag_and_look(from, -60., cx, |cx| {
        let after = edge("environment-resize", cx);
        assert!((before - after - 60.).abs() < GRAB, "{before} to {after}");
        assert_eq!(environment_width(cx), set, "nothing's saved mid-drag");
    });
    let saved = environment_width(cx);
    assert!((saved - set - 60.).abs() < GRAB, "{set} to {saved}");
}

/// The edge, the glass between the tab's island and the panel's, is picked up across all of it,
/// the resize cursor over all of it.
#[gpui_kit::test]
fn the_edge_is_picked_up_across_the_glass_between_the_islands(cx: &mut TestAppContext) {
    let (window, _, _) = cloud("right-panel-reach", &["reach"], cx);
    act(window, ToggleEnvironment, cx);
    let near = theme::GUTTER / 2. - 1.;
    draw(window, cx);
    for reach in [-near, near] {
        picked_up(window, reach, &format!("{reach} from the edge"), cx);
    }
}

/// Picks the edge up `reach` across from its middle and drags it 30 points left: the resize
/// cursor shows there, and the panel widens by about as far.
fn picked_up(window: AnyWindowHandle, reach: f32, what: &str, cx: &mut TestAppContext) {
    let middle = center_of(window, "environment-resize", cx);
    let at = point(middle.x + px(reach), middle.y);
    assert_eq!(
        cursor_at(window, at, cx),
        CursorStyle::ResizeColumn,
        "{what}"
    );
    let set = environment_width(cx);
    drag(window, at, at - point(px(30.), px(0.)), cx);
    let grown = environment_width(cx) - set;
    assert!((grown - 30.).abs() < 10., "{what}: it widened {grown}");
}

/// What Toggle Environment does, as the panel's button does: it opens the panel and closes it,
/// and the panel opens again after it's closed.
#[gpui_kit::test]
fn a_panel_closed_by_its_action_opens_again(cx: &mut TestAppContext) {
    let (window, shell, _) = cloud("right-panel-reopen", &["reopen"], cx);
    for open in [true, false, true, false] {
        act(window, ToggleEnvironment, cx);
        assert_eq!(shows(&shell, cx), open, "after toggling it to {open}");
    }
}

/// A worktree's panel is beside its own tabs alone: a pinned or an unpinned page shown, no
/// worktree's, hides it, and the worktree's tab shown again finds it as it was. Asked for over
/// such a page, it shows beside its worktree's tab.
#[gpui_kit::test]
fn a_worktrees_panel_hides_while_a_page_of_no_worktree_shows(cx: &mut TestAppContext) {
    let (window, shell, _) = cloud("right-panel-apart", &["apart"], cx);
    let key = pin(window, &shell, &["https://a.example/"], cx)[0];
    let panel = |cx: &mut TestAppContext| drawn(window, "environment-resize", cx).is_some();
    let workspace = |cx: &mut TestAppContext, change: &dyn Fn(Win, &mut Workspace)| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                change(by, &mut shared.workspace);
                cx.notify();
            });
        });
    };
    let on_page = |cx: &TestAppContext| {
        cx.read(|cx| shell.read(cx).shared.read(cx).workspace.apart_shown(Win::Main))
    };
    let show_page = |cx: &mut TestAppContext| {
        workspace(cx, &|_, workspace| {
            let at = workspace.pinned_at(key).expect("pinned");
            assert!(workspace.show_pinned(at));
        });
        draw(window, cx);
    };
    let (project, branch) = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        workspace.selected_checkout(Win::Main).unwrap()
    });
    let show_tab = |cx: &mut TestAppContext| {
        workspace(cx, &|by, workspace| workspace.select_tab(by, project, branch, 0));
        draw(window, cx);
    };
    show_tab(cx);
    act(window, ToggleEnvironment, cx);
    assert!(panel(cx), "beside the worktree's tab");
    show_page(cx);
    assert!(!panel(cx), "a pinned page shows");
    show_tab(cx);
    assert!(panel(cx), "back with the worktree's tab");

    show_page(cx);
    shell.update(cx, |shell, cx| shell.set_environment_panel_open(true, cx));
    draw(window, cx);
    assert!(panel(cx) && !on_page(cx), "asked for, beside its worktree's tab");
    act(window, ToggleEnvironment, cx);
    assert!(!panel(cx), "closed while it's there");

    act(window, ToggleEnvironment, cx);
    open_page(window, &shell, Some("https://b.example/"), cx);
    workspace(cx, &|by, workspace| {
        let at = workspace.shown_tab(by).expect("the page's tab");
        assert!(workspace.loosen_tab(by, at, usize::MAX));
    });
    draw(window, cx);
    assert!(on_page(cx) && !panel(cx), "an unpinned page shows");
}
