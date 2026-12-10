//! How Add Server's sheet closes: by its Close or Done, or, once the server is ready and this Mac
//! keeps a Claude account the server isn't paired with, by Next, which goes on to pairing it
//! (`super::super::pairing`) in a dialog of its own over the app's window. While a terminal's
//! program runs, it asks first.

use gpui_kit::{App, Context, Window};

use super::AddHost;
use super::terminal::Held;
use crate::modal;
use crate::settings_view::remote_access::over_window;
use crate::settings_view::field_dialog::Leave;
use crate::settings_view::remote_access::pairing;

/// What the sheet closes for: only that, or to go on to pairing the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Closing {
    Only,
    Pairing,
}

impl AddHost {
    /// What the sheet's last button closes it for once the command ran, the sheet being `done`:
    /// to go on to pairing the server, once it's done and this Mac keeps a Claude account the
    /// server isn't paired with; else only that.
    pub(super) fn ending(&self, done: bool, cx: &App) -> Closing {
        let pairs = || {
            (self.stage.host()).is_some_and(|server| !pairing::unpaired(server, cx).is_empty())
        };
        if done && pairs() { Closing::Pairing } else { Closing::Only }
    }

    /// Closes the sheet for `closing`; while a terminal's program runs, asks first.
    pub(super) fn close(&mut self, closing: Closing, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminal.as_ref().is_some_and(Held::running) && self.closing.is_none() {
            self.closing = Some(closing);
            return cx.notify();
        }
        modal::dismiss(window, cx);
        if let (Closing::Pairing, Some((server, name))) = (closing, self.stage.answered()) {
            let asked = pairing::unpaired(server, cx);
            over_window(cx, move |window, cx| {
                pairing::open((server, &name), asked, Leave::Skip, window, cx);
            });
        }
    }
}
