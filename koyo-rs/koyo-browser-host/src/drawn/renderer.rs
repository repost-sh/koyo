//! The drawn watcher's renderer side: as a page's main frame makes a script context, a watcher
//! runs in it that hears the page made visible (`visibilitychange`) and tells the browser
//! process once the page has made a frame since, two animation frames on: the first begins the
//! frame, the second runs once it was made. A page shown again over and over before it drew is
//! told of once. It runs only as the page is shown, so a page left alone costs nothing.
//!
//! What it uses it takes as it starts, before the page's own scripts run, so a page that wraps
//! `requestAnimationFrame` isn't woken by it.
use super::TOLD;
use cef::{Frame, V8Context};

/// The watcher, a function of the native one it reports through, which stays in its closure
/// so the page never sees it.
const WATCHER: &str = "(report) => { const frame = requestAnimationFrame.bind(window); \
let asked = false; \
const drew = () => { asked = false; report(); }; \
document.addEventListener('visibilitychange', () => { \
if (document.visibilityState !== 'visible' || asked) return; \
asked = true; frame(() => frame(drew)); }, { capture: true, passive: true }); }";

/// Runs the watcher in the context `frame` just made, if it's a page's main frame.
pub(crate) fn context_created(frame: &Frame, context: &mut V8Context) {
    crate::watcher::install(frame, context, WATCHER, TOLD);
}
