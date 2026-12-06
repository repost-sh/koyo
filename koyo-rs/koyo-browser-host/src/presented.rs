//! A frame of a page on screen since the engine showed it ([`HostEvent::Presented`]). Each time
//! a page is shown, for the first time or again, Chromium measures the time until its content
//! is on screen, as it measures a tab switch, and once the frame is presented, by the page's
//! renderer or, where the frame it had was kept while it was hidden, by its window's compositor,
//! tells the client with a process message from the browser process itself
//! (`page-presented-after-shown.patch`). The page's view, hidden in its pane until then, fades
//! in (`native.rs`), and the app is told, once a showing (`docs/native-pages.md` 5).
//!
//! The frame Chromium counts is the first it presents, whatever is in it, and a page shown as
//! it starts loading has no document to draw yet: that frame is the engine's white. The view
//! faded in over it and stayed white until the page painted, a white pane for 50 to 300 ms and
//! more as each of eight dark sites was opened in a tab, recorded on the owner's screen
//! (2026-12-06); a tab loaded as it's first selected did the same over its picture. So a page
//! that has painted nothing isn't on screen by Chromium's frame: it is once it has painted,
//! which its renderer says ([`renderer`]), and the frame that painted it is on screen by then.

use cef::{CefString, ImplProcessMessage, ProcessMessage};
use koyo_browser_ipc::{HostEvent, PaneId};

pub(crate) mod renderer;

/// Koyo's patch that has Chromium say when a page shown is on screen: the host runs on no
/// framework without it (`framework.rs`).
pub(crate) const PATCH: &str = "page-presented-after-shown";

/// The patch's process message, which comes from the browser process.
pub(crate) const TOLD: &str = "Koyo.presented";

/// The paint watcher's process message, which comes from the page's renderer.
const PAINTED: &str = "koyo-painted";

/// `pane`'s page has a frame on screen since it was shown.
pub(crate) fn presented(pane: PaneId) {
    if crate::native::presented(pane) {
        crate::host::send(&HostEvent::Presented { pane });
    }
}

/// A process message from a page's renderer: `true` when it was the paint watcher's, whose
/// page has painted, or has nothing to paint.
pub(crate) fn from_renderer(pane: PaneId, message: &ProcessMessage) -> bool {
    if CefString::from(&message.name()).to_string() != PAINTED {
        return false;
    }
    if crate::native::painted(pane) {
        crate::host::send(&HostEvent::Presented { pane });
    }
    true
}
