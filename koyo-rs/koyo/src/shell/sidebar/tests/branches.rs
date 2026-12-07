//! A branch's row with the tabs in the sidebar (`docs/layout.md`, Sidebar): clicked, it collapses
//! its tabs and opens them again, or, with none, selects its branch; dragged, it takes the branch
//! to another place among the project's, kept for the next launch. Its Changes and Files show its
//! panel. A branch is called by its branch in words. Its tabs coming back collapsed with the
//! window are in `shell/kept/tests/collapsed.rs`.

use std::path::PathBuf;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use koyo_git::{Head, Worktree};

use super::{chat, drag, drawn, sidebar_shell};
use crate::files::tests::tabs;
use crate::model::{BranchUnit, PaneKind};
use crate::place::{HostId, WorktreeId};
use crate::projects::read_worktrees;
use crate::right_panel::View;
use crate::settings::{self, BranchPrefix, Tabs};
use crate::shell::Shell;
use crate::test_support::{center_of, click, close_shown, draw, git, hover, press, shell_window};

/// The sidebar with the tabs in it on a project `name` with worktrees `feat` and `fix` beside its
/// main checkout, listed in that order: the window, the shell and the main checkout.
pub(super) fn with_worktrees(
    name: &str,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>, PathBuf) {
    let (window, shell, roots) = sidebar_shell(&[name], cx);
    let root = roots[0].clone();
    for branch in ["feat", "fix"] {
        let folder = root.with_file_name(format!("{name}-{branch}"));
        let _ = std::fs::remove_dir_all(&folder);
        let folder = folder.to_str().unwrap();
        git(&root, &["worktree", "add", "-q", "-b", branch, folder]);
    }
    let order = [root.clone()]
        .into_iter()
        .chain(["feat", "fix"].map(|branch| root.with_file_name(format!("{name}-{branch}"))))
        .collect();
    cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.set_worktree_order(&WorktreeId::here(&root), order);
        });
    });
    shell.update(cx, |shell, cx| {
        shell.show_worktrees(&root, read_worktrees(&root), cx);
        cx.notify();
    });
    draw(window, cx);
    assert_eq!(listed(&shell, cx), ["main", "feat", "fix"]);
    (window, shell, root)
}

/// The folder of the worktree on `branch` of the first project.
pub(super) fn folder_of(shell: &Shell, branch: &str) -> PathBuf {
    let units = &shell.workspace.projects[0].branches;
    let unit = (units.iter()).find(|unit| unit.name() == branch);
    unit.expect("the worktree").worktree.path.clone()
}

/// The first project's worktrees, by name, in the order they're listed.
fn listed(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<String> {
    cx.read(|cx| {
        let units = &shell.read(cx).workspace.projects[0].branches;
        units.iter().map(|unit| unit.name().to_string()).collect()
    })
}

/// Closes the window of `shell`, as quitting does, and opens the app's window again, as the
/// next launch does: what it shows then.
fn relaunch(
    window: AnyWindowHandle,
    shell: Entity<Shell>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>) {
    drop(shell);
    (cx.update_window(window, |_, window, _| window.remove_window())).unwrap();
    cx.run_until_parked();
    let (window, shell) = shell_window(cx);
    shell.update(cx, |shell, cx| {
        for project in shell.workspace.local_paths() {
            shell.show_worktrees(&project, read_worktrees(&project), cx);
        }
    });
    draw(window, cx);
    (window, shell)
}

/// Whether the tabs of the first project's main checkout are collapsed.
fn collapsed(shell: &Entity<Shell>, cx: &TestAppContext) -> bool {
    cx.read(|cx| shell.read(cx).workspace.projects[0].branches[0].is_collapsed())
}

#[gpui_kit::test]
fn a_branchs_row_collapses_its_tabs_and_opens_them_again(cx: &mut TestAppContext) {
    let (window, shell, roots) = sidebar_shell(&["sidebar-collapse"], cx);
    let root = roots[0].clone();
    shell.update(cx, |shell, cx| {
        shell.workspace.push_tab(chat("one"));
        cx.notify();
    });
    draw(window, cx);
    let shows = |window, cx: &mut TestAppContext| {
        assert!(drawn(window, "sidebar-branch-0-0", cx).is_some(), "the branch's row");
        drawn(window, "tab-0-0-0", cx).is_some()
    };
    assert!(shows(window, cx));
    assert!(!collapsed(&shell, cx));

    click(window, "sidebar-branch-0-0", cx);
    assert!(collapsed(&shell, cx));
    assert!(
        !shows(window, cx),
        "collapsed: its tabs hidden, the tab shown too"
    );
    let tab_shown = cx.read(|cx| shell.read(cx).workspace.shown_tab());
    assert_eq!(tab_shown, Some((0, 0, 0)), "still the tab shown");

    click(window, "sidebar-branch-0-0", cx);
    assert!(!collapsed(&shell, cx));
    assert!(shows(window, cx), "open again");
    let project = WorktreeId::here(&root);
    let kept = cx.read(|cx| (settings::get(cx).project_looks.iter()).any(|look| look.project == project));
    assert!(!kept, "the settings keep nothing of it");
}

/// Opens a tab from the launcher pane, as ⌘T and Return do.
fn open_new_tab(window: AnyWindowHandle, cx: &mut TestAppContext) {
    press(window, "cmd-t enter", cx);
    cx.run_until_parked();
}

/// A branch whose tabs were collapsed has none collapsed once its last tab closes: the launcher
/// pane it shows then, and the tab opened in its place, are listed under its row.
#[gpui_kit::test]
fn a_tab_opened_after_a_collapsed_branchs_last_tab_closed_is_listed(cx: &mut TestAppContext) {
    let (window, shell, _) = sidebar_shell(&["sidebar-collapse-closed"], cx);
    shell.update(cx, |shell, cx| {
        shell.workspace.push_tab(chat("one"));
        cx.notify();
    });
    draw(window, cx);
    click(window, "sidebar-branch-0-0", cx);
    assert!(drawn(window, "tab-0-0-0", cx).is_none(), "collapsed");

    close_shown(window, &shell, cx);
    draw(window, cx);
    assert_eq!(tabs(&shell, cx), ["[New Tab]"], "its last tab closed");

    open_new_tab(window, cx);
    assert_eq!(tabs(&shell, cx), ["[New tab]"]);
    assert!(drawn(window, "tab-0-0-0", cx).is_some(), "listed under its branch's row");
}

/// With the tabs placed as `placed`, a click on the row of a branch with no tab selects it: the
/// window shows its launcher pane, and ⌘T and Return open a tab on it in that pane's place, listed with its tabs, the tab shown before
/// left on its own branch.
fn a_click_on_a_tabless_branchs_row_selects_it_for_cmd_t(
    name: &str,
    placed: Tabs,
    cx: &mut TestAppContext,
) {
    let (window, shell, root) = with_worktrees(name, cx);
    cx.update(|cx| settings::update(cx, |settings| settings.tabs = placed));
    shell.update(cx, |shell, cx| {
        shell.workspace.push_tab(chat("on main"));
        cx.notify();
    });
    draw(window, cx);
    let feat = cx.read(|cx| folder_of(shell.read(cx), "feat"));
    let shown = |cx: &TestAppContext| {
        cx.read(|cx| {
            let workspace = &shell.read(cx).workspace;
            let selected = workspace.branch().map(|unit| unit.worktree.path.clone());
            (selected, workspace.tab_shown().map(|tab| tab.first().title.to_string()))
        })
    };
    assert_eq!(shown(cx), (Some(root), Some("on main".into())));

    click(window, "sidebar-branch-0-1", cx);
    let launcher = Some("New Tab".into());
    assert_eq!(shown(cx), (Some(feat.clone()), launcher), "feat selected, its launcher pane shown");

    open_new_tab(window, cx);
    assert_eq!(tabs(&shell, cx), ["[New tab]"], "a new tab on feat, shown");
    assert_eq!(shown(cx).0, Some(feat), "feat still selected");
    assert!(drawn(window, "tab-0-1-0", cx).is_some(), "its row listed");
    let main = cx.read(|cx| shell.read(cx).workspace.projects[0].branches[0].tabs().len());
    assert_eq!(main, 1, "main keeps its one tab");
}

#[gpui_kit::test]
fn with_the_tabs_on_the_top_rail_a_tabless_branchs_row_selects_it_for_cmd_t(
    cx: &mut TestAppContext,
) {
    a_click_on_a_tabless_branchs_row_selects_it_for_cmd_t("sidebar-tabless-rail", Tabs::TopRail, cx);
}

#[gpui_kit::test]
fn with_the_tabs_in_the_sidebar_a_tabless_branchs_row_selects_it_for_cmd_t(
    cx: &mut TestAppContext,
) {
    a_click_on_a_tabless_branchs_row_selects_it_for_cmd_t("sidebar-tabless-side", Tabs::Sidebar, cx);
}

/// The Changes and Files buttons in a pane's header are the selected branch's: they show its panel
/// on their view and close it pressed again, and once another branch is selected, they're that
/// one's. A branch's row has none.
#[gpui_kit::test]
fn the_panel_buttons_show_the_selected_branchs_panel_and_close_it(cx: &mut TestAppContext) {
    let (window, shell, root) = with_worktrees("sidebar-panel-buttons", cx);
    let with_a_tab = |cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            shell.workspace.new_tab(PaneKind::Chat);
            cx.notify();
        });
    };
    with_a_tab(cx);
    let feat = cx.read(|cx| folder_of(shell.read(cx), "feat"));
    let shown = |cx: &TestAppContext| {
        cx.read(|cx| {
            let shell = shell.read(cx);
            let selected = shell
                .workspace
                .branch()
                .map(|unit| unit.worktree.path.clone());
            (selected, shell.right_panel.shown_view())
        })
    };
    let main = Some(root);
    assert_eq!(shown(cx), (main.clone(), None));
    hover(window, center_of(window, "sidebar-branch-0-1", cx), cx);
    draw(window, cx);
    let row = drawn(window, "sidebar-branch-0-1", cx).expect("feat's row");
    let files = drawn(window, "toggle-files-0-0", cx).expect("main's Files");
    assert!(!row.contains(&files.center()), "none on a branch's row");

    click(window, "toggle-files-0-0", cx);
    assert_eq!(shown(cx), (main.clone(), Some(View::Files)), "main's files");
    click(window, "toggle-changes-0-0", cx);
    assert_eq!(shown(cx), (main.clone(), Some(View::Changes)));
    click(window, "toggle-changes-0-0", cx);
    assert_eq!(shown(cx), (main, None), "pressed again, closed");

    click(window, "sidebar-branch-0-1", cx);
    with_a_tab(cx);
    draw(window, cx);
    assert!(
        drawn(window, "toggle-files-0-0", cx).is_none(),
        "main's are gone"
    );
    click(window, "toggle-files-0-1", cx);
    assert_eq!(shown(cx), (Some(feat), Some(View::Files)), "feat's files");
}

#[gpui_kit::test]
fn a_worktree_dragged_by_its_row_moves_and_the_next_launch_keeps_it(cx: &mut TestAppContext) {
    let (window, shell, root) = with_worktrees("sidebar-reorder", cx);
    shell.update(cx, |shell, cx| {
        shell.workspace.select_branch(0, 2);
        shell.workspace.push_tab(chat("one"));
        shell.workspace.select_branch(0, 0);
        cx.notify();
    });
    draw(window, cx);
    drag(window, "sidebar-branch-0-0", "tab-0-2-0", cx);
    assert_eq!(listed(&shell, cx), ["feat", "fix", "main"]);
    let selected = cx.read(|cx| shell.read(cx).workspace.branch().map(BranchUnit::name));
    assert_eq!(selected.as_deref(), Some("main"), "still selected");
    let project = WorktreeId::here(&root);
    let kept = cx.read(|cx| settings::get(cx).worktree_order(&project).to_vec());
    let order = shell.read_with(cx, |shell, _| shell.workspace.projects[0].worktree_paths());
    assert_eq!(kept, order, "kept as listed");

    let (window, shell) = relaunch(window, shell, cx);
    assert_eq!(
        listed(&shell, cx),
        ["feat", "fix", "main"],
        "as it was left"
    );
    drag(window, "sidebar-branch-0-2", "sidebar-branch-0-0", cx);
    assert_eq!(listed(&shell, cx), ["main", "feat", "fix"]);
}

/// A worktree of `tabs` tabs at `path`.
fn unit(path: &str, is_main: bool, tabs: usize) -> BranchUnit {
    let mut unit = BranchUnit::new(HostId::This, Worktree {
        path: path.into(),
        head: Head::Branch("feat".into()),
        is_main,
    });
    for _ in 0..tabs {
        unit.push(chat("a chat"));
    }
    unit
}

#[test]
fn a_worktree_is_called_by_its_branch_in_words_without_the_persons_prefix() {
    let named = |branch: &str| {
        let mut named = unit("/work/x", false, 0);
        named.worktree.head = Head::Branch(branch.into());
        named
    };
    let called = |branch, prefix| named(branch).title(prefix).to_string();
    let mine = Some("schulzfel");
    assert_eq!(called("schulzfel/some-nasty-name", mine), "Some nasty name");
    assert_eq!(called("schulzfel/fix_login", mine), "Fix login");
    assert_eq!(called("main", mine), "Main");
    assert_eq!(
        called("feat/login", mine),
        "Feat/login",
        "another prefix stays"
    );
    assert_eq!(
        called("schulzfelix/x", mine),
        "Schulzfelix/x",
        "only the whole prefix"
    );
    assert_eq!(
        called("schulzfel/x", None),
        "Schulzfel/x",
        "no prefix known"
    );
    let mut detached = named("x");
    detached.worktree.head = Head::Detached("0123456789abcdef".into());
    assert_eq!(detached.title(mine), "detached at 0123456");
}

#[test]
fn the_persons_own_prefix_is_the_one_new_worktrees_get() {
    let user = Some("schulzfel");
    assert_eq!(BranchPrefix::GitHubUser.own(user), user);
    assert_eq!(BranchPrefix::GitHubUser.own(None), None, "no user known");
    let custom = BranchPrefix::Custom(" team ".into());
    assert_eq!(custom.own(user), Some("team"));
    assert_eq!(
        BranchPrefix::Custom("  ".into()).own(user),
        None,
        "an empty one is none"
    );
    assert_eq!(BranchPrefix::None.own(user), None);
}
