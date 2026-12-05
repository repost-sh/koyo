//! A page drew again after it was out of sight ([`HostEvent::Drawn`]): the renderer's watcher
//! hears the page made visible and says so once a frame of it has been made (`renderer`); the
//! host tells the app, which shows what the page last looked like over it until then
//! (`docs/native-pages.md` 5).
use cef::{CefString, ImplProcessMessage, ProcessMessage};
use koyo_browser_ipc::{HostEvent, PaneId};

pub(crate) mod renderer;

/// The watcher's process messages' name.
const TOLD: &str = "koyo-drawn";

/// A process message from a page's renderer: `true` when it was the watcher's, which the app is
/// told.
pub(crate) fn from_renderer(pane: PaneId, message: &ProcessMessage) -> bool {
    if CefString::from(&message.name()).to_string() != TOLD {
        return false;
    }
    crate::host::send(&HostEvent::Drawn { pane });
    true
}
