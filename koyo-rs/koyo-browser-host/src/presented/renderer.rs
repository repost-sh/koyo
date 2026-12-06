//! The paint watcher's renderer side: as a page's main frame makes a script context, a watcher
//! runs in it that tells the browser process, once, when the document first paints: Chromium
//! records that (`first-paint`, of anything but the engine's own background) once the frame is
//! on screen, and the watcher hears of it then. A document that paints nothing is never
//! recorded, so the watcher also speaks as the third frame after the document loaded is
//! drawn: a paint in the first of them is on screen and recorded by then, and a document with
//! none has nothing to paint. A hidden page draws no frames and paints nothing, and says so
//! once it's shown.
use super::PAINTED;
use cef::{Frame, V8Context};

/// The watcher, a function of the native one it reports through, which stays in its closure
/// so the page never sees it. What it uses it takes as it starts, before the page's own
/// scripts run.
const WATCHER: &str = "(report) => { const Seen = PerformanceObserver, frame = requestAnimationFrame.bind(window); \
let said = false; \
const say = () => { if (!said) { said = true; report(); } }; \
new Seen((list) => { if (list.getEntries().length > 0) say(); }).observe({ type: 'paint', buffered: true }); \
const loaded = () => { let left = 3; const drawn = () => { left -= 1; if (left > 0) frame(drawn); else say(); }; frame(drawn); }; \
if (document.readyState === 'complete') loaded(); else addEventListener('load', loaded); }";

/// Runs the watcher in the context `frame` just made, if it's a page's main frame.
pub(crate) fn context_created(frame: &Frame, context: &mut V8Context) {
    crate::watcher::install(frame, context, WATCHER, PAINTED);
}
