//! The shell in a window of its own, over checkouts of the test's own, as tests open it.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext, px, size};

use super::{draw, in_window, init, repo};
use crate::model::PaneKind;
use crate::place::{HostId, WorktreeId};
use crate::projects::read_worktrees;
use crate::shell::{KeptWindow, Shell};

/// The shell in a laptop-sized window, each of `roots` a project in its sidebar, as this
/// machine's host lists them and git their worktrees, the last selected. A window opened after
/// lists them too, as one the app opens again does.
pub fn shell_with(roots: &[&Path], cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    cx.executor().allow_parking();
    cx.update(init);
    let (window, shell) = shell_window(cx);
    shell.update(cx, |shell, cx| {
        let listed: Vec<_> = roots.iter().copied().map(WorktreeId::here).collect();
        shell.take_projects(HostId::This, listed.clone(), cx);
        for root in roots {
            shell.show_worktrees(root, read_worktrees(root), cx);
        }
        let last = listed.last().and_then(|id| shell.workspace.project_index(id));
        if last.is_some() {
            shell.workspace.select_project(last);
        }
    });
    (window, shell)
}

/// The shell over a checkout of its own with a README, selected and drawn: the window, the shell
/// and the checkout.
pub fn shell_on(name: &str, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>, PathBuf) {
    let root = repo(name, &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    draw(window, cx);
    (window, shell, root)
}

/// The shell over a checkout of its own whose one tab, a chat, is shown, motion reduced so what
/// moves is where it goes at once: the window and the shell.
pub fn shell_on_chat(name: &str, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    let (window, shell, _) = shell_on(name, cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    shell.update(cx, |shell, cx| {
        shell.workspace.new_tab(PaneKind::Chat);
        cx.notify();
    });
    draw(window, cx);
    (window, shell)
}

/// The shell in a laptop-sized window of its own, as the app opens it.
pub fn shell_window(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    in_window(size(px(1400.), px(900.)), cx, |window, cx| {
        cx.new(|cx| Shell::new(window, KeptWindow::default(), cx))
    })
}

/// Selects the checkout at `root` in the sidebar.
pub fn select(shell: &Entity<Shell>, root: &Path, cx: &mut TestAppContext) {
    shell.update(cx, |shell, cx| {
        let project = shell.workspace.project_index(&WorktreeId::here(root)).unwrap();
        assert!(shell.workspace.select_worktree(project, root));
        cx.notify();
    });
    cx.run_until_parked();
}
