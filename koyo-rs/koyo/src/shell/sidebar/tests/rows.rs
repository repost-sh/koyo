//! The sidebar's rows in a test window: a project's row folding its branches away, a branch's row
//! one step in from it, its + and its chevron, and projects and branches dragged into the order
//! the person likes;
//! `space_switch` has the space shown and the switching between spaces, and `tab_places` the tabs
//! moving between the top rail and the sidebar.

use std::path::PathBuf;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext, VisualTestContext, point, px};
use koyo_agent::model::{Status, ThreadSummary};

use super::tab_places::with_feat;
use crate::model::{NewPane, PaneKind, Win};
use crate::place::Seat;
use crate::projects::read_worktrees;
use crate::settings::{self, SetTabs, Tabs};
use crate::shell::{NewChatIn, NewTerminalIn, Shell};
use crate::test_support::{
    act, center_of, click, draw, drawn, git, hold, hover, let_go, move_held, repo, shell_on,
    shell_with,
};

/// A project's row folds its branches away and brings them back, kept in the settings; folded, it
/// shows the mark its branch's row showed, a chat at work there, the pointer on it or not. Its
/// menu, pressed, leaves it as it was.
#[gpui_kit::test]
fn a_projects_row_folds_its_branches_away_and_shows_their_mark(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("sidebar-fold", cx);
    let summary = ThreadSummary {
        status: Status::Working,
        ..crate::chat::tests::summary("0001", &root, "A chat", true)
    };
    crate::chat::tests::tell(&shell, summary, cx);
    let project = Seat::here(&root).stand_in_key();
    let folded = |cx: &TestAppContext| cx.read(|cx| settings::get(cx).is_folded(&project));
    assert!(drawn(window, "sidebar-branch-0-0", cx).is_some());
    let mark = |cx: &mut TestAppContext| drawn(window, "sidebar-project-mark-0", cx).is_some();
    assert!(!mark(cx), "open: the branch's row says it");

    click(window, "sidebar-project-0", cx);
    assert!(folded(cx));
    assert!(drawn(window, "sidebar-branch-0-0", cx).is_none(), "its branches folded away");
    assert!(mark(cx), "folded: the project's row says it, under the pointer");
    hover(window, point(px(900.), px(450.)), cx);
    assert!(mark(cx), "and away from it");

    click(window, "sidebar-project-menu-0", cx);
    assert!(folded(cx), "its menu leaves it folded");

    click(window, "sidebar-project-0", cx);
    assert!(!folded(cx));
    assert!(drawn(window, "sidebar-branch-0-0", cx).is_some(), "its branches back");
    assert!(!mark(cx));
}

/// The sidebar on projects `one` and `two`, `one` with worktrees `feat` and `fix` beside its
/// main checkout: the window, the shell, and the projects' folders.
fn two_projects(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>, [PathBuf; 2]) {
    let roots =
        ["sidebar-drag-one", "sidebar-drag-two"].map(|name| repo(name, &[("README.md", "hi\n")]));
    for branch in ["feat", "fix"] {
        let folder = roots[0].with_file_name(format!("sidebar-drag-one-{branch}"));
        let _ = std::fs::remove_dir_all(&folder);
        git(&roots[0], &["worktree", "add", "-q", "-b", branch, folder.to_str().unwrap()]);
    }
    let (window, shell) = shell_with(&[&roots[0], &roots[1]], cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.show_worktrees(&roots[0], read_worktrees(&roots[0]), cx);
        });
        cx.notify();
    });
    draw(window, cx);
    (window, shell, roots)
}

/// Takes up what `from` names by its middle and lets it go a little past the middle of what `to`
/// names, drawing at each step as a person's drag would be drawn.
fn drag_past(
    window: AnyWindowHandle,
    from: &'static str,
    to: &'static str,
    cx: &mut TestAppContext,
) {
    let from = center_of(window, from, cx);
    let to = center_of(window, to, cx) + point(px(0.), px(4.));
    hold(window, from, cx);
    move_held(window, to, cx);
    draw(window, cx);
    let_go(window, to, cx);
}

/// A project dragged by its row goes to another place among the projects, and a branch dragged
/// by its row among its project's; both orders are saved for the next launch.
#[gpui_kit::test]
fn projects_and_their_branches_are_dragged_into_the_order_the_person_likes(
    cx: &mut TestAppContext,
) {
    let (window, shell, roots) = two_projects(cx);
    let projects = |cx: &TestAppContext| {
        cx.read(|cx| {
            let space = settings::get(cx).shown_space().unwrap();
            space.projects.clone()
        })
    };
    let [first, second] = roots.clone().map(|root| Seat::here(root).stand_in_key());
    assert_eq!(projects(cx), [first.clone(), second.clone()]);

    drag_past(window, "sidebar-project-0", "sidebar-branch-1-0", cx);
    assert_eq!(projects(cx), [second, first.clone()], "saved");
    let listed = cx.read(|cx| shell.read(cx).shared.read(cx).workspace.local_paths());
    assert_eq!(listed, [roots[1].clone(), roots[0].clone()], "listed");

    let names = |cx: &TestAppContext| {
        cx.read(|cx| {
            let project = &shell.read(cx).shared.read(cx).workspace.projects[1];
            project
                .branches
                .iter()
                .map(|unit| unit.name().to_string())
                .collect::<Vec<_>>()
        })
    };
    let before = names(cx);
    assert_eq!(before.len(), 3, "{before:?}");
    drag_past(window, "sidebar-branch-1-0", "sidebar-branch-1-2", cx);
    let after = names(cx);
    let first_last = [before[1].clone(), before[2].clone(), before[0].clone()];
    assert_eq!(after, first_last, "the first now last");
    let kept = cx.read(|cx| settings::get(cx).worktree_order(&first).len());
    assert_eq!(kept, 3, "the order saved");
}

/// ⌘B folds the sidebar away, compact mode, and leaves the top rail with the selected checkout's
/// tabs, which stay to pick.
#[gpui_kit::test]
fn compact_mode_keeps_the_tabs_in_the_top_rail(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("sidebar-compact-tabs", cx);
    cx.update(|cx| {
        settings::update(cx, |settings| settings.tabs = Tabs::TopRail);
        cx.set_reduce_motion(true);
    });
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(by, NewPane::Chat);
            cx.notify();
        });
    });
    draw(window, cx);
    crate::test_support::press(window, "cmd-b", cx);
    assert!(drawn(window, "sidebar-branch-0-0", cx).is_none(), "the sidebar folded away");
    let new_tab = center_of(window, "new-tab-button", cx);
    assert!(new_tab.y < px(crate::theme::TITLE_BAR_HEIGHT), "the tabs in the rail: {new_tab:?}");
}

/// With the tabs on the top rail, a branch's header says how its checkout's doing after its
/// words and before its +, as the apps' headers do: the spinner while a chat in it works.
#[gpui_kit::test]
fn a_branch_header_says_its_chat_works_after_its_words(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("sidebar-branch-mark", cx);
    cx.update(|cx| settings::update(cx, |settings| settings.tabs = Tabs::TopRail));
    let summary = ThreadSummary {
        status: Status::Working,
        ..crate::chat::tests::summary("0001", &root, "A chat", true)
    };
    crate::chat::tests::tell(&shell, summary, cx);
    draw(window, cx);
    let mut vcx = VisualTestContext::from_window(window, cx);
    let title = vcx.debug_bounds("sidebar-branch-title-0-0").expect("the branch's title");
    let mark = vcx.debug_bounds("sidebar-branch-mark-0-0").expect("the spinner on its row");
    let plus = vcx.debug_bounds("sidebar-branch-new-0-0").expect("the branch's +");
    assert!(title.right() < mark.left(), "{mark:?} after {title:?}");
    assert!(mark.right() <= plus.left(), "{mark:?} before {plus:?}");
}

/// A branch's row is as wide as its project's, so its background lit under the pointer or
/// selected is the sidebar's width, and its glyph starts where its project's name does.
#[gpui_kit::test]
fn a_branchs_glyph_starts_where_its_projects_name_does_and_its_row_is_as_wide(cx: &mut TestAppContext) {
    let (window, _, _) = shell_on("sidebar-indent", cx);
    let bounds = |selector: &'static str, cx: &mut TestAppContext| {
        drawn(window, selector, cx).unwrap_or_else(|| panic!("{selector} is drawn"))
    };
    let (project, branch) = (bounds("sidebar-project-0", cx), bounds("sidebar-branch-0-0", cx));
    assert_eq!((branch.left(), branch.size.width), (project.left(), project.size.width));
    let name = bounds("sidebar-project-name-0", cx);
    let glyph = bounds("sidebar-branch-icon-0-0", cx);
    assert_eq!(glyph.left(), name.left(), "{glyph:?} under {name:?}");
}

/// A worktree's + makes a chat or a terminal in a tab of its own on that worktree, selecting it
/// first, whichever was selected; a test has no host's daemon to start a terminal, so only its
/// selecting shows here. Its chevron is there while its tabs are listed under it, and collapses
/// them and brings them back as a click on its header does; with the tabs on the rail it has
/// none to fold, and no chevron.
#[gpui_kit::test]
fn a_worktrees_plus_makes_a_tab_on_it_and_its_chevron_folds_its_tabs(cx: &mut TestAppContext) {
    let (window, shell, [_, _, feat]) = with_feat("sidebar-branch-plus", cx);
    act(window, SetTabs(Tabs::Sidebar), cx);
    let seat = Seat::here(&feat);
    let on_feat = |cx: &TestAppContext| {
        cx.read(|cx| {
            let workspace = &shell.read(cx).shared.read(cx).workspace;
            let (project, branch) = workspace.unit_at(&seat).expect("feat");
            let unit = &workspace.projects[project].branches[branch];
            let kinds: Vec<PaneKind> = (unit.tabs().iter()).map(|tab| tab.first().kind()).collect();
            let selected = workspace.project(Win::Main).map(|project| project.active_branch(Win::Main));
            (selected, kinds, unit.is_collapsed())
        })
    };
    let select_main = |cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            (shell.shared).update(cx, |shared, _| shared.workspace.select_branch(by, 0, 0));
        });
    };
    assert_eq!(on_feat(cx), (Some(0), vec![], false), "main selected, feat with no tab");
    assert!(drawn(window, "sidebar-branch-fold-0-1", cx).is_none(), "no tab, nothing to fold");

    act(window, NewChatIn(seat.stand_in_id()), cx);
    let (selected, kinds, _) = on_feat(cx);
    assert_eq!(selected, Some(1), "feat selected for its chat");
    assert!(kinds.contains(&PaneKind::Chat), "a chat on feat: {kinds:?}");
    select_main(cx);
    act(window, NewTerminalIn(seat.stand_in_id()), cx);
    assert_eq!(on_feat(cx).0, Some(1), "feat selected for its terminal");

    click(window, "sidebar-branch-fold-0-1", cx);
    assert!(on_feat(cx).2, "its chevron collapses its tabs");
    click(window, "sidebar-branch-fold-0-1", cx);
    assert!(!on_feat(cx).2, "and brings them back");

    act(window, SetTabs(Tabs::TopRail), cx);
    assert!(drawn(window, "sidebar-branch-new-0-1", cx).is_some(), "its + on the rail too");
    assert!(drawn(window, "sidebar-branch-fold-0-1", cx).is_none(), "no chevron on the rail");
}
