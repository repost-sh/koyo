//! The shell in a laptop-sized window of its own, as the app opens it, over projects of the
//! tests' own: the window and the shell a test drives, a checkout selected and drawn.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext, px, size};

use super::{draw, in_window, init, repo};
use crate::blocking::in_test;
use crate::model::{NewPane, Win};
use crate::place::before::Naming;
use crate::place::{HostId, Seat};
use crate::projects::read_worktrees;
use crate::shell::{KeptWindow, Shared, Shell};

/// The shell in a laptop-sized window, each of `roots` a project in its sidebar, as this
/// machine's host lists them and git their worktrees, the last selected.
pub fn shell_with(roots: &[&Path], cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    cx.executor().allow_parking();
    cx.update(init);
    reopened(roots, cx)
}

/// A window opened again, as the app opens one once another closed, each of `roots` listed in it
/// as this machine's host lists them again once it's open, the last selected.
pub fn reopened(roots: &[&Path], cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    let (window, shell) = shell_window(cx);
    list_here(&shell, roots, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, _| {
            let last = (roots.last())
                .and_then(|root| shared.workspace.project_at(&Seat::here(*root)));
            if last.is_some() {
                shared.workspace.select_project(last);
            }
        });
    });
    (window, shell)
}

/// A window opened as the app opens one, kept at `path` and brought back as that file has it,
/// before any host lists its projects.
pub fn kept_window(path: &Path, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    let kept = in_test(|may| KeptWindow::at(Some(path.to_owned()), &Naming::default(), may));
    window_with(kept, cx)
}

/// Has `shell` take `roots` as this machine's host lists them, and git their worktrees.
pub fn list_here(shell: &Entity<Shell>, roots: &[&Path], cx: &mut TestAppContext) {
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            let listed: Vec<_> = (roots.iter().copied())
                .map(|root| Seat::here(root).stand_in_project())
                .collect();
            shared.take_projects(HostId::This, listed, cx);
            for root in roots {
                shared.show_worktrees(root, read_worktrees(root), cx);
            }
        });
    });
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
    window_with(KeptWindow::default(), cx)
}

/// The main window's shell in a laptop-sized window, the app's projects and what runs behind
/// their panes kept as `kept` has them.
fn window_with(kept: KeptWindow, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    in_window(size(px(1400.), px(900.)), cx, |window, cx| {
        let shared = cx.new(|cx| Shared::new(kept, cx));
        cx.new(|cx| Shell::new(window, shared, Win::Main, cx))
    })
}

/// The shell's window selects the checkout at `root` in the sidebar.
pub fn select(shell: &Entity<Shell>, root: &Path, cx: &mut TestAppContext) {
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            assert!(shared.workspace.select_at(by, &Seat::here(root)));
            cx.notify();
        });
    });
    cx.run_until_parked();
}
