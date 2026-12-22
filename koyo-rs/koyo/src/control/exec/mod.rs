//! The executors: each operation carried out on the window's shell, answering its own output
//! ([`Run`]). Reads and quick changes answer at once; what waits on git, the terminal daemon or a
//! file being written answers from a task, git's work off the UI thread. A destructive call
//! first has its question for the person made, naming exactly what it would do.

mod accounts;
mod activity;
mod app;
mod beside;
mod browser;
mod chat;
mod desktop;
mod device;
mod file;
mod info;
mod kept;
mod open;
mod operations;
mod pane;
mod project;
mod select;
mod settings;
mod tab;
mod worktree;

use gpui_kit::base::Root;
use gpui_kit::{AnyWindowHandle, App, Context, Entity, Task, Window};
use koyo_app_api::ControlError;

use super::Caller;
use crate::model::Win;
use crate::shell::Shell;

pub(crate) use accounts::account;
pub(crate) use app::status as app_status;
#[cfg(test)]
pub(crate) use browser::{DECLINED_FOR, IDLE, OTHERS_WAIT, declines_kept};
pub(crate) use browser::{
    joined as client_joined, left as client_left, prune as consents_follow,
    rescope as consents_rescope,
};
pub(crate) use operations::Run;
pub(crate) use project::list as project_list;
pub(crate) use settings::get as settings_values;
pub(crate) use tab::{Listed, listed as tabs_listed, of as tabs_of};

/// An operation's answer: now, or once its task is done.
pub(crate) enum Exec<T> {
    Ready(Result<T, ControlError>),
    Later(Task<Result<T, ControlError>>),
}

impl<T> From<Result<Exec<T>, ControlError>> for Exec<T> {
    /// An operation that waits on a task, or why it couldn't start.
    fn from(started: Result<Exec<T>, ControlError>) -> Exec<T> {
        started.unwrap_or_else(|error| Exec::Ready(Err(error)))
    }
}

/// The main window, and its shell, while it's open.
pub(crate) fn main_shell(cx: &App) -> Option<(AnyWindowHandle, Entity<Shell>)> {
    shells(cx).find(|(_, shell)| shell.read(cx).win == Win::Main)
}

/// A window drawing a shell, and its shell, while one's open: the main window, or else a window
/// a tab or a project was torn off into, what's asked of the app as a whole asked over it.
pub(crate) fn front_shell(cx: &App) -> Option<(AnyWindowHandle, Entity<Shell>)> {
    main_shell(cx).or_else(|| shells(cx).next())
}

/// Each window drawing a shell, and its shell.
fn shells(cx: &App) -> impl Iterator<Item = (AnyWindowHandle, Entity<Shell>)> + '_ {
    cx.windows().into_iter().filter_map(|window| {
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
    ControlError::not_found(
        "Koyo's window is closed, and the person opens it: ask them to, then try again.",
    )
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
