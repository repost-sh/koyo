//! This Mac, as a `Seen` lends it to a caller that sees the whole window: the app, and the
//! right to block, which koyo-hygiene keeps every executor from taking from `blocking`
//! itself.

use gpui_kit::{App, BackgroundExecutor, Task};

use crate::blocking::{self, Blocking};

/// This Mac, lent for one executor's call: its app, and the right to block.
pub(crate) struct Mac<'a> {
    cx: &'a mut App,
}

impl<'a> Mac<'a> {
    pub(super) fn lent(cx: &'a mut App) -> Mac<'a> {
        Mac { cx }
    }

    /// The app.
    pub fn app(self) -> &'a mut App {
        self.cx
    }

    /// The right to block, for the work the call starts, now or from its task.
    pub fn blocks(&self) -> Blocks {
        Blocks(())
    }
}

/// The right to block a [`Mac`] lent: work off the main thread, or as the app quits.
#[derive(Clone, Copy)]
pub(crate) struct Blocks(());

impl Blocks {
    /// Runs `work` on the background executor, where blocking is fine.
    pub fn spawn<T: Send + 'static>(
        self,
        executor: &BackgroundExecutor,
        work: impl FnOnce(Blocking<'_>) -> T + Send + 'static,
    ) -> Task<T> {
        blocking::spawn(executor, work)
    }

    /// Runs `work` as the app quits.
    pub fn on_quit(self, cx: &mut App, work: impl FnMut(Blocking<'_>, &mut App) + 'static) {
        blocking::on_quit(cx, work);
    }
}
