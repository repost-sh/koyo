//! What the tests of the panes' kinds share: terminals the daemon lists, a device to show, and
//! the launcher of a launcher pane.

use std::path::Path;

use gpui_kit::{Entity, TestAppContext};

use super::terminal_listed;
use crate::devices::Chosen;
use crate::launcher::Launcher;
use crate::shell::Shell;

/// The daemon lists the terminals `listed`, each by its handle and its name, at their prompts in
/// the checkout at `worktree`, which `shell` takes, each to a tab there.
pub fn terminals_listed(
    shell: &Entity<Shell>,
    worktree: &Path,
    listed: &[(&str, &str)],
    cx: &mut TestAppContext,
) {
    let listed = (listed.iter())
        .map(|(handle, name)| terminal_listed(handle, name, worktree))
        .collect();
    let host = crate::place::HostId::This;
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.take_terminals(host, &[worktree.to_owned()], listed, cx);
        });
    });
}

/// An iPhone 17 Pro of Koyo's simulators, known by `udid`.
pub fn iphone(udid: &str) -> Chosen {
    Chosen {
        udid: udid.into(),
        name: "iPhone 17 Pro".into(),
        ipad: false,
        phone: false,
    }
}

/// The launcher of the pane the person is in, in the tab shown, when that pane is a launcher.
pub fn launcher_in(shell: &Entity<Shell>, cx: &TestAppContext) -> Option<Entity<Launcher>> {
    cx.read(|cx| {
        let shell = shell.read(cx);
        (shell.shared.read(cx))
            .launcher_entered(shell.win)
            .and_then(|pane| shell.shared.read(cx).launchers.view(pane).cloned())
    })
}
