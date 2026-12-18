//! Files: opened in a worktree's Editor at a line and column, a picture, a drawing or a PDF in
//! a viewer's tab instead; and a worktree's changes, in its Editor's Source Control.

use gpui_kit::App;
use koyo_app_api::ControlError;
use koyo_app_api::ops::file::{ChangesOpenInput, FileOpenInput};
use koyo_app_api::ops::shared::PanePlace;

use super::super::{Caller, policy};
use super::{Exec, info, open, select, try_update_shell};

/// Opens a file on its worktree, relative to the checkout unless it's absolute: shown, taking
/// the keyboard, when `select` says or as the person set what agents open to show; else out of
/// sight, the window kept where it was. Answered once a remote worktree's host has the file to
/// show, or refused it.
pub(crate) fn open(caller: &Caller, input: &FileOpenInput, cx: &mut App) -> Exec<PanePlace> {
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
        let (pane, said) =
            open::on_checkout(shell, at, shown, window, cx, |shell, seat, window, cx| {
                open::open_file(shell, seat, &input.path, position, shown, window, cx)
            })?;
        Ok((info::place(shell, pane, cx)?, said))
    });
    match opened {
        Ok((place, said)) => Exec::Later(cx.spawn(async move |_| {
            open::refusal_of(said.await)?;
            Ok(place)
        })),
        Err(refused) => Exec::Ready(Err(refused)),
    }
}

/// Shows what a worktree changed in its Editor's Source Control: shown when `select` says or
/// as the person set what agents open to show, else out of sight.
pub(crate) fn changes_open(
    caller: &Caller,
    input: &ChangesOpenInput,
    cx: &mut App,
) -> Exec<PanePlace> {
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
        info::place(shell, pane, cx)
    });
    Exec::Ready(opened)
}
