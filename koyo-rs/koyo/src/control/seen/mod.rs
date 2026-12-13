//! The window as one caller sees it: what the pipeline and the topics hand the executors in
//! place of the app. An executor reaches the window through its resolvers, which give targets
//! (`targets`), its lists and reads (`lists`), and its acts on those targets (`acts`); work
//! that waits does so through `later`, which hands its task a [`Later`] that gives the `Seen`
//! again. What each sees is its caller's sight (`sight`): the whole window for a caller of this
//! Mac, its seat for a chat on a server, held to its worktree there; what a seat makes is
//! bounded (`bounds`). A caller of this Mac is also lent its [`Mac`], the app and the right to
//! block, for the executors the window alone doesn't serve; a seat never is, so it never gets
//! the app. Nothing under `exec/` has either otherwise. The shell's helpers live here, beside
//! what hands them their app, and `control::main_shell` serves the rest of Koyo.

mod acts;
mod bounds;
pub(super) mod info;
mod kept;
mod lists;
mod mac;
pub(super) mod open;
pub(super) mod resolve;
mod sight;
mod targets;
mod window;

use gpui_kit::base::Root;
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Context, Entity, Task, Window};
use koyo_app_control::{ControlError, ErrorCode};

use super::Caller;
use super::caller::Sight;
use crate::shell::Shell;

pub(crate) use acts::{Branching, ChatsRead, Closing, Inspecting};
pub(crate) use bounds::follow as follow_bounds;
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

    /// This Mac, lent to a caller that sees the whole window; a seat is refused it.
    pub fn mac(&mut self) -> Result<Mac<'_>, ControlError> {
        match self.caller.sight {
            Sight::Whole => Ok(Mac::lent(self.cx)),
            Sight::Seat(_) => Err(ControlError::new(ErrorCode::Unsupported, "That needs this Mac.")),
        }
    }

    /// What the caller sees.
    fn sight(&self) -> &'a Sight {
        &self.caller.sight
    }

    /// Runs `work`, which waits, in a task of its own, handed a [`Later`] that gives this
    /// caller's `Seen` again whenever it acts on the window.
    pub fn later<R: 'static>(&mut self, work: impl AsyncFnOnce(&mut Later) -> R + 'static) -> Task<R> {
        let caller = self.caller.clone();
        self.cx.spawn(async move |cx: &mut AsyncApp| {
            let mut later = Later {
                caller,
                cx: cx.clone(),
            };
            work(&mut later).await
        })
    }

    /// Reads the shell, while the window is open.
    fn read<R>(
        &self,
        read: impl FnOnce(&Shell, &App) -> Result<R, ControlError>,
    ) -> Result<R, ControlError> {
        let (_, shell) = main_shell(self.cx).ok_or_else(window_closed)?;
        read(shell.read(self.cx), self.cx)
    }

    /// Changes the shell in its window, which answers what it made or why it couldn't.
    fn change<R>(
        &mut self,
        change: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> Result<R, ControlError>,
    ) -> Result<R, ControlError> {
        try_update_shell(self.cx, change)
    }
}

/// A call's work once it waited: its caller, and the app, which it lends only as a `Seen` of
/// that caller's.
pub(crate) struct Later {
    caller: Caller,
    cx: AsyncApp,
}

impl Later {
    /// Runs `work` on the window as the call's caller sees it now.
    pub fn update<R>(&mut self, work: impl FnOnce(&mut Seen) -> R) -> R {
        let caller = &self.caller;
        self.cx.update(|cx| work(&mut Seen::new(caller, cx)))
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
