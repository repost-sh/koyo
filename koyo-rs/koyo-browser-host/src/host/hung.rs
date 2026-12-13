//! A page whose renderer stops answering, which Chrome asks the person to wait for or exit:
//! CEF's callback is kept with the pane until the app answers for the person
//! ([`koyo_browser_ipc::AppRequest::Hung`]), the page answers again, or its renderer goes.

use cef::{ImplUnresponsiveProcessCallback, UnresponsiveProcessCallback};
use koyo_browser_ipc::{HostEvent, Hung, PaneId};

use super::{send, with_pane};

/// `pane`'s renderer stopped answering: the app is told, and `callback` kept for its answer.
/// Whether the pane is open, as only an open one's is kept and told.
pub(crate) fn unresponsive(pane: PaneId, callback: UnresponsiveProcessCallback) -> bool {
    let kept = with_pane(pane, |p| p.hung = Some(callback)).is_some();
    if kept {
        send(&HostEvent::Unresponsive { pane });
    }
    kept
}

/// `pane`'s renderer answers again: the app is told, if it was told it had stopped and hasn't
/// answered for it since.
pub(crate) fn responsive(pane: PaneId) {
    if with_pane(pane, |p| p.hung.take()).flatten().is_some() {
        send(&HostEvent::Responsive { pane });
    }
}

/// The app's answer for `pane`'s page that stopped answering, if it still hasn't.
pub(super) fn answer(pane: PaneId, choice: Hung) {
    let callback = with_pane(pane, |p| {
        let callback = p.hung.take();
        p.stopped = callback.is_some() && choice == Hung::Stop;
        callback
    });
    if let Some(callback) = callback.flatten() {
        decide(&callback, choice);
    }
}

/// Has Chromium wait for the page that stopped answering, which starts its hang timer again,
/// or stop its renderer, as `choice` says. Neither waits for the page.
fn decide(callback: &UnresponsiveProcessCallback, choice: Hung) {
    match choice {
        Hung::Wait => callback.wait(),
        Hung::Stop => callback.terminate(),
    }
}

/// `pane`'s renderer went: whether the person had it stopped, which is said once.
pub(super) fn gone(pane: PaneId) -> bool {
    with_pane(pane, |p| {
        p.hung = None;
        std::mem::take(&mut p.stopped)
    })
    .unwrap_or(false)
}
