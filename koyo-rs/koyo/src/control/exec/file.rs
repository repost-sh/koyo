//! Files: opened in a worktree's Editor at a line and column, a picture, a drawing or a PDF in
//! a viewer's tab instead; and a worktree's changes, in its Editor's Source Control.

use gpui_kit::App;
use koyo_app_control::ControlError;
use koyo_app_control::ops::file::{ChangesOpenInput, FileOpenInput};

use super::super::{Caller, policy};
use super::{Exec, info, open, output, select, try_update_shell};

/// Opens a file on its worktree, relative to the checkout unless it's absolute: shown, taking
/// the keyboard, when `select` says or as the person set what agents open to show; else out of
/// sight, the window kept where it was.
pub(crate) fn open(caller: &Caller, input: &FileOpenInput, cx: &mut App) -> Exec {
    let shown = policy::shows(input.select, cx);
    let opened = try_update_shell(cx, |shell, window, cx| {
        let at = select::worktree(
            caller,
            &shell.shared.read(cx).workspace,
            input.worktree.as_deref(),
            None,
        )?;
        if input.line.is_none() && input.column.is_some() {
            return Err(ControlError::invalid_input("`column` needs a `line`."));
        }
        let position = (input.line, input.column);
        let pane = open::on_checkout(shell, at, shown, window, cx, |shell, root, window, cx| {
            open::open_file(shell, root, &input.path, position, shown, window, cx)
        })?;
        output(&info::place(shell, pane, cx)?)
    });
    Exec::Ready(opened)
}

/// Shows what a worktree changed in its Editor's Source Control: shown when `select` says or
/// as the person set what agents open to show, else out of sight.
pub(crate) fn changes_open(caller: &Caller, input: &ChangesOpenInput, cx: &mut App) -> Exec {
    let shown = policy::shows(input.select, cx);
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
        output(&info::place(shell, pane, cx)?)
    });
    Exec::Ready(opened)
}
