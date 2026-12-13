//! The shell in a laptop-sized window of its own, as the app opens it, over projects of the
//! tests' own: the window and the shell a test drives, a checkout selected and drawn.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext, px, size};

use super::{draw, in_window, init, repo};
use crate::model::NewPane;
use crate::projects::read_worktrees;
use crate::shell::{KeptWindow, Shared, Shell};

/// The shell in a laptop-sized window, each of `roots` a project in its sidebar.
pub fn shell_with(roots: &[&Path], cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    cx.executor().allow_parking();
    cx.update(init);
    let (window, shell) = shell_window(cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            for root in roots {
                shared.workspace.add_project(root.to_path_buf());
                shared.show_worktrees(root, read_worktrees(root), cx);
            }
            shared.save_projects(cx);
        });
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
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(by, NewPane::Chat);
            cx.notify();
        });
    });
    draw(window, cx);
    (window, shell)
}

/// The shell in a laptop-sized window of its own, as the app opens it.
pub fn shell_window(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    in_window(size(px(1400.), px(900.)), cx, |window, cx| {
        let shared = cx.new(|cx| Shared::new(KeptWindow::default(), cx));
        cx.new(|cx| Shell::new(window, shared, crate::model::Win::Main, cx))
    })
}

/// Selects the checkout at `root` in the sidebar.
pub fn select(shell: &Entity<Shell>, root: &Path, cx: &mut TestAppContext) {
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let project = shared.workspace.project_index(root).unwrap();
            assert!(shared.workspace.select_worktree(by, project, root));
            cx.notify();
        });
    });
    cx.run_until_parked();
}
