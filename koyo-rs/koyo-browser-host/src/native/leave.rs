//! A page's views leaving the view of the app's that showed them, in the two steps the app
//! takes as its own frames reach the screen (`NativePage::leave` in the app).

use koyo_browser_ipc::PaneId;
use objc2_app_kit::NSView;

use super::settle::settle;
use super::{page, reveal};

/// `container` is about to stop showing `pane`'s page ([`release`]): the page's views show
/// nothing in it from the next frame Core Animation commits, and stay in it. The engine hides a
/// page as its views leave their window, and what it shows of a page it hides, the page's
/// background, white for most, comes from its own process: it reached the screen a refresh
/// ahead of the views' own going, though that was sent first (`reveal::vanish`), and showed
/// through the page arriving, still fading in over it. A grey frame came of it 14 times in
/// 808 tab switches a few milliseconds apart, recorded on the owner's screen (2026-12-05), and
/// none in 608 with the engine told a frame later. So the views show nothing a frame before
/// the engine hears of it: the app calls this once the frame it drew without the page is on
/// screen, and [`release`] once the next one is. A page another view shows by then ([`super::place`])
/// is that view's, and shows there as it did.
pub fn withdraw(pane: PaneId, container: &NSView) {
    let views = page(pane, |entry| {
        let held = entry.shown_by(container);
        entry.withdrawn |= held;
        entry.views.clone().filter(|_| held)
    });
    if let Some((compositor, web)) = views.flatten() {
        reveal::hide([&compositor, &web]);
    }
}

/// `container` no longer shows `pane`'s page: its views are parked, or taken out of every
/// window, by whether the page is on screen for the engine.
pub fn release(pane: PaneId, container: &NSView) {
    let left = page(pane, |entry| {
        let left = entry.shown_by(container);
        if left {
            entry.shown_in = None;
            entry.withdrawn = false;
        }
        left
    });
    if left == Some(true) {
        settle(pane);
    } else if left.is_none() {
        super::settle::release_pending(pane, container);
    }
}
