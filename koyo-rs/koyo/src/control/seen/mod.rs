//! The window as one caller sees it: what the pipeline and the topics hand the executors in
//! place of the app. Every caller sees the whole window, so a `Seen` lends its [`Mac`], the app
//! and the right to block, to every executor; nothing under `exec/` has either otherwise. The
//! shell's helpers live here, beside what hands them their app, and `control::main_shell`
//! serves the rest of Koyo.

mod mac;
pub(super) mod resolve;

use gpui_kit::base::Root;
use gpui_kit::{AnyWindowHandle, App, Context, Entity, Window};
use koyo_app_control::ControlError;

use super::Caller;
use crate::shell::Shell;

pub(crate) use mac::{Blocks, Mac};

/// The window as `caller` sees it, over the app.
pub(crate) struct Seen<'a> {
    caller: &'a Caller,
    cx: &'a mut App,
}

impl<'a> Seen<'a> {
    /// The window as `caller` sees it.
    pub fn new(caller: &'a Caller, cx: &'a mut App) -> Seen<'a> {
        Seen { caller, cx }
    }

    /// Who sees it.
    pub fn caller(&self) -> &'a Caller {
        self.caller
    }

    /// This Mac, lent to a caller that sees the whole window.
    pub fn mac(&mut self) -> Mac<'_> {
        Mac::lent(self.cx)
    }
}

/// The window showing the shell, and the shell, while the window is open.
pub(crate) fn main_shell(cx: &App) -> Option<(AnyWindowHandle, Entity<Shell>)> {
    cx.windows().into_iter().find_map(|window| {
        let shell = window
            .read::<Root, _, _>(cx, |root, cx| root.read(cx).view().clone())
            .ok()
            .and_then(|view| view.downcast::<Shell>().ok())
            .or_else(|| window.read::<Shell, _, _>(cx, |shell, _| shell).ok())?;
        Some((window, shell))
    })
}

/// Why an operation on the window can't be carried out while it's closed.
pub(crate) fn window_closed() -> ControlError {
    ControlError::not_found("Koyo's window is closed. Call app_focus to open it, then try again.")
}

/// Runs `change` on the shell in its window.
pub(crate) fn update_shell<R>(
    cx: &mut App,
    change: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
) -> Result<R, ControlError> {
    let (window, shell) = main_shell(cx).ok_or_else(window_closed)?;
    window
        .update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| change(shell, window, cx))
        })
        .map_err(|error| {
            ControlError::internal(format!("Koyo's window couldn't be reached: {error}"))
        })
}

/// Runs `change` on the shell in its window, which answers the operation's output or why it
/// failed.
pub(crate) fn try_update_shell<R>(
    cx: &mut App,
    change: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> Result<R, ControlError>,
) -> Result<R, ControlError> {
    update_shell(cx, change)?
}
