//! A worktree's changes, in its Editor's Source Control.

use gpui_kit::App;
use koyo_app_api::ops::file::ChangesOpenInput;
use koyo_app_api::ops::shared::PanePlace;

use super::super::Caller;
use super::{Exec, info, open, select, try_update_shell};

/// Shows what a worktree changed in its Editor's Source Control: shown when `select` says, else
/// out of sight.
pub(crate) fn changes_open(
    caller: &Caller,
    input: &ChangesOpenInput,
    cx: &mut App,
) -> Exec<PanePlace> {
    let shown = input.select;
    let opened = try_update_shell(cx, |shell, window, cx| {
        let at = select::worktree(
            caller,
            &shell.shared.read(cx).workspace,
            input.worktree.as_deref(),
            None,
        )?;
        let pane = open::on_checkout(shell, at, shown, window, cx, |shell, _, window, cx| {
            open::open_changes(shell, shown, window, cx)
        })?;
        info::place(shell, pane, cx)
    });
    Exec::Ready(opened)
}
