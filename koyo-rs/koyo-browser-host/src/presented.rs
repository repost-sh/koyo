//! A frame of a page on screen since the engine showed it ([`HostEvent::Presented`]). Each time
//! a page is shown, for the first time or again, Chromium measures the time until its content
//! is on screen, as it measures a tab switch, and once the frame is presented, by the page's
//! renderer or, where the frame it had was kept while it was hidden, by its window's compositor,
//! tells the client with a process message from the browser process itself
//! (`page-presented-after-shown.patch`). The page's view, hidden in its pane until then, fades
//! in (`native.rs`), and the app is told, once a showing (`docs/native-pages.md` 5).

use koyo_browser_ipc::{HostEvent, PaneId};

/// Koyo's patch that has Chromium say when a page shown is on screen: the host runs on no
/// framework without it (`framework.rs`).
pub(crate) const PATCH: &str = "page-presented-after-shown";

/// The patch's process message, which comes from the browser process.
pub(crate) const TOLD: &str = "Koyo.presented";

/// `pane`'s page has a frame on screen since it was shown.
pub(crate) fn presented(pane: PaneId) {
    if crate::native::presented(pane) {
        crate::host::send(&HostEvent::Presented { pane });
    }
}
