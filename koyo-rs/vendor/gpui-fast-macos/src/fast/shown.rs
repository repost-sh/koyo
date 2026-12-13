// Koyo: which of a window's frames are on screen.
//
// A frame GPUI presents is on its way to the screen and not on it: Core Animation shows it two
// or three refreshes later, by itself. What an app changes in the window's native views lands
// sooner, with the next transaction, and nothing ties the two together: presenting the frame
// in the same transaction (`FrameAtOnce`) lands them in the same refresh most times and not
// every time, as recorded on the owner's screen (2026-12-05: one frame in a hundred a refresh
// late, the view's change showing over the frame before). So a change that only looks right
// over the new frame, a native view leaving the window, waits for the frame instead: the
// window's renderer hears from Metal as each frame it presented reaches the screen
// (`MetalRenderer::tell_shown`), and the app is told then ([`drawn_frame_shown`]).
//
// Metal gives the time a frame was shown at (`presentedTime`) only on a display that times what
// it shows, and there only of a frame presented in a run of them: the first two or three a
// window presents after its link rested reach the screen with no time. So while the app waits,
// the window presents its layer again at each tick of its link (`view_tick`), and the link
// runs on, until a frame is told: three to five frames in, 100 ms or so after the frame waited
// for was drawn, where that frame itself took about 50 to show. A frame Metal hands back with
// no time tells nothing there: Metal hands such frames back as early as 30 ms before they're
// on screen (`MetalRenderer::tell_shown`).
//
// A display that times nothing, as a virtual display, gives no frame a time, and there Metal
// hands each frame back about a refresh before it's on screen. Recorded on a virtual display
// at 60 Hz (2026-12-08, with the display's own pictures from `ScreenCaptureKit` saying which
// frame it showed at each refresh): none of 66 frames had a time; each was handed back 0.5 to
// 8 ms after a refresh; of the 55 the pictures could be read for, 54 were first on screen at
// the refresh after they were handed back, and one 4 ms before it was. So there a frame is on
// screen at the first refresh after Metal handed it back, which the window's link says as it
// ticks (`timestamp`, [`ShownFrames::refreshed`]); with no frame told, a page waiting for one
// never left the window, which presented again at every tick. Recorded the same way on the
// Mac's own display, 6 of 66 frames had no time, one of them handed back 16.6 ms before it was
// on screen, as on the owner's. Which kind a display is, is learned: one is known to time
// what it shows once Metal gave a frame on it a time, as it does frames in a run
// ([`TIMED_DISPLAYS`]); until then it's taken for one that doesn't.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use core_graphics::display::CGDirectDisplayID;
use futures::channel::oneshot;
use objc2::runtime::AnyObject;
use objc2_quartz_core::CACurrentMediaTime;
use parking_lot::{Mutex, MutexGuard};
use raw_window_handle as rwh;

use crate::renderer;
use crate::window::{MacWindowState, get_window_state};

/// The displays the app's windows were on, by their `CGDirectDisplayID`, each with whether it's
/// known to time what it shows: Metal gave a frame of any window's on it the time it was shown
/// at. Learned for the app as a whole, so a window new to a display that times frames ignores
/// the frames Metal hands back with no time there from its first. A window looks its display up
/// as it goes to it, and learns and asks of it from then on without the lock.
static TIMED_DISPLAYS: Mutex<Vec<(CGDirectDisplayID, Arc<AtomicBool>)>> =
    parking_lot::const_mutex(Vec::new());

/// Whether `display` is known to time what it shows, shared with every window on it.
fn timed_display(display: CGDirectDisplayID) -> Arc<AtomicBool> {
    let mut displays = TIMED_DISPLAYS.lock();
    if let Some((_, timed)) = displays.iter().find(|(known, _)| *known == display) {
        return timed.clone();
    }
    let timed = Arc::new(AtomicBool::new(false));
    displays.push((display, timed.clone()));
    timed
}

/// The frames a window's own layer was presented, by the renderer's count of them: the last
/// one known to be on screen, and who waits for a later one.
#[derive(Default)]
pub(crate) struct ShownFrames {
    shown: Mutex<Shown>,
}

#[derive(Default)]
struct Shown {
    last: u64,
    waiting: Vec<(u64, oneshot::Sender<()>)>,
    /// Whether the display the window is on is known to time what it shows ([`TIMED_DISPLAYS`]);
    /// none while `AppKit` says it's on none.
    timed: Option<Arc<AtomicBool>>,
    /// The frames Metal handed back with no time, each with when it did, on Core Animation's
    /// clock, while the window's display isn't known to time what it shows.
    untimed: Vec<(u64, f64)>,
}

impl Shown {
    /// Whether the window's display is known to time what it shows.
    fn timed(&self) -> bool {
        self.timed
            .as_ref()
            .is_some_and(|timed| timed.load(Ordering::Relaxed))
    }
}

impl ShownFrames {
    /// The frames `renderer`, a window's own, presents from now on.
    pub(crate) fn of(renderer: &mut renderer::Renderer) -> Arc<Self> {
        let frames = Arc::<Self>::default();
        let told = frames.clone();
        renderer.tell_shown(Arc::new(move |frame, shown_at| {
            told.handed_back(frame, shown_at, CACurrentMediaTime());
        }));
        frames
    }

    /// The window is on `display` from now on, none while `AppKit` says it's on none. Told as
    /// the window's link is made anew, wherever its display may have changed.
    pub(crate) fn on_display(&self, display: Option<CGDirectDisplayID>) {
        let timed = display.map(timed_display);
        self.shown.lock().timed = timed;
    }

    /// Metal handed `frame` back at `at`, on Core Animation's clock, with the time it was shown
    /// at, none if it gave none. A frame with a time is on screen, and the window's display is
    /// known to time what it shows from then on. One with none is on screen at the display's
    /// next refresh ([`Self::refreshed`]) where the display isn't. Called on Metal's thread.
    fn handed_back(&self, frame: u64, shown_at: Option<f64>, at: f64) {
        let mut shown = self.shown.lock();
        if shown_at.is_some() {
            if let Some(timed) = &shown.timed {
                timed.store(true, Ordering::Relaxed);
            }
            Self::show(shown, frame);
        } else if !shown.timed() {
            shown.untimed.push((frame, at));
        }
    }

    /// The window's display showed a frame at `at`, on Core Animation's clock, as its link says
    /// as it ticks (`timestamp`). Where the display isn't known to time what it shows, each
    /// frame Metal handed back before then is on screen. Returns whether anything still waits
    /// for a frame to be on screen ([`Self::awaited`]). Called on the main thread.
    pub(crate) fn refreshed(&self, at: f64) -> bool {
        let mut shown = self.shown.lock();
        if shown.untimed.is_empty() {
            return !shown.waiting.is_empty();
        }
        if shown.timed() {
            shown.untimed.clear();
            return !shown.waiting.is_empty();
        }
        let mut on_screen = None;
        shown.untimed.retain(|&(frame, handed_back)| {
            let before = handed_back < at;
            if before {
                on_screen = on_screen.max(Some(frame));
            }
            !before
        });
        match on_screen {
            Some(frame) => Self::show(shown, frame),
            None => !shown.waiting.is_empty(),
        }
    }

    /// `frame` is on screen, and so is all that waited for it or an earlier one: a frame Core
    /// Animation dropped for a later one is never on screen itself. Returns whether anything
    /// still waits.
    fn show(mut shown: MutexGuard<'_, Shown>, frame: u64) -> bool {
        shown.last = shown.last.max(frame);
        let last = shown.last;
        let (ready, waiting) = std::mem::take(&mut shown.waiting)
            .into_iter()
            .partition::<Vec<_>, _>(|(awaited, _)| *awaited <= last);
        shown.waiting = waiting;
        let awaited = !shown.waiting.is_empty();
        drop(shown);
        for (_, tell) in ready {
            tell.send(()).ok();
        }
        awaited
    }

    /// Whether anything waits for a frame to be on screen.
    pub(crate) fn awaited(&self) -> bool {
        !self.shown.lock().waiting.is_empty()
    }

    /// Resolves once `frame` is on screen, at once if it is, and is cancelled when the window
    /// closes before.
    fn wait(&self, frame: u64) -> oneshot::Receiver<()> {
        let (tell, told) = oneshot::channel();
        let mut shown = self.shown.lock();
        if frame <= shown.last {
            tell.send(()).ok();
        } else {
            shown.waiting.push((frame, tell));
        }
        told
    }
}

/// Resolves once `frame` of the window `state` is on screen, and wakes the window's link if
/// it rests while the frame isn't: it's at the link's ticks that the window presents again
/// for Metal to give a frame a time, and that a display that times nothing is seen to have
/// shown a frame handed back with none.
fn wait_shown(state: &MacWindowState, frame: u64) -> oneshot::Receiver<()> {
    let told = state.frames_shown.wait(frame);
    if state.frames_shown.awaited()
        && let Some(frames) = state.view_frames()
    {
        frames.wake();
    }
    told
}

/// Koyo: resolves once the frame `window` drew last is on screen: the one its layer was
/// presented last or, where GPUI has drawn since and not presented, or the layer still waits
/// for a drawable to draw it into, the next; for a window that has shown no frame yet, its
/// first. Cancelled when the window closes first. None for a window `AppKit` doesn't draw, as a
/// test's.
pub fn drawn_frame_shown(window: &gpui::Window) -> Option<oneshot::Receiver<()>> {
    let window_state = state_of(window)?;
    let state = window_state.lock();
    let awaited = window.frame_awaits_presenting() || state.fast_composition.awaits_drawable();
    let frame = state.renderer.presented() + u64::from(awaited);
    Some(wait_shown(&state, frame.max(1)))
}

/// Koyo: resolves once a frame `window` presents from now on is on screen, whatever it draws.
/// What the app changed in the window's native views before asking is on screen by then: Core
/// Animation shows such a change at a refresh soon after, and a frame no sooner than the
/// refresh after it's presented. Cancelled and none as [`drawn_frame_shown`] is.
pub fn next_frame_shown(window: &gpui::Window) -> Option<oneshot::Receiver<()>> {
    let window_state = state_of(window)?;
    let state = window_state.lock();
    Some(wait_shown(&state, state.renderer.presented() + 1))
}

/// Koyo: whether the frame `window` is drawing lands on screen with the window's native views:
/// one presented in Core Animation's transaction (`FrameAtOnce`, a live resize), which shows
/// it with what the app changes in those views as it's drawn. Any other frame reaches the
/// screen by itself, after them ([`drawn_frame_shown`]). False for a window `AppKit` doesn't
/// draw.
pub fn frame_lands_with_views(window: &gpui::Window) -> bool {
    state_of(window).is_some_and(|state| state.lock().renderer.presents_with_transaction())
}

/// The state of `window`, where `AppKit` draws it.
fn state_of(window: &gpui::Window) -> Option<Rc<Mutex<MacWindowState>>> {
    let handle = rwh::HasWindowHandle::window_handle(window).ok()?;
    let rwh::RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    // SAFETY: the `AppKit` handle of a GPUI window is its `MacWindow`'s view, which holds the
    // window's state while it's open, and the window is open while the app holds it.
    let view = unsafe { appkit.ns_view.cast::<AnyObject>().as_ref() };
    Some(unsafe { get_window_state(view) })
}

#[cfg(test)]
mod tests {
    use super::ShownFrames;

    fn told(wait: &mut futures::channel::oneshot::Receiver<()>) -> Option<bool> {
        match wait.try_recv() {
            Ok(Some(())) => Some(true),
            Ok(None) => None,
            Err(_) => Some(false),
        }
    }

    /// A window's frames, on `display`, which is the test's own: what the app learns of a
    /// display is learned for every window on it, and the tests share the app's.
    fn frames_on(display: u32) -> ShownFrames {
        let frames = ShownFrames::default();
        frames.on_display(Some(display));
        frames
    }

    /// Metal hands `frame` back with the time it was shown at, `at`.
    fn timed(frames: &ShownFrames, frame: u64, at: f64) {
        frames.handed_back(frame, Some(at), at + 0.0005);
    }

    #[test]
    fn a_frame_is_awaited_until_it_or_a_later_one_is_on_screen() {
        let frames = frames_on(0x5E1F_0001);
        let mut first = frames.wait(1);
        let mut third = frames.wait(3);
        assert_eq!(told(&mut frames.wait(0)), Some(true), "nothing presented is nothing to wait for");
        assert_eq!((told(&mut first), told(&mut third)), (None, None));

        timed(&frames, 2, 0.1);
        assert_eq!(told(&mut first), Some(true), "a frame dropped for a later one shown counts");
        assert_eq!(told(&mut third), None);
        assert_eq!(told(&mut frames.wait(2)), Some(true), "a frame on screen is told at once");

        timed(&frames, 1, 0.11);
        assert_eq!(told(&mut third), None, "an earlier frame told late changes nothing");
        assert!(frames.awaited(), "the window presents on while a frame is waited for");
        timed(&frames, 3, 0.12);
        assert_eq!(told(&mut third), Some(true));
        assert!(!frames.awaited());
    }

    #[test]
    fn on_a_display_that_times_nothing_a_frame_is_on_screen_at_the_refresh_after_it_is_handed_back() {
        let frames = frames_on(0x5E1F_0002);
        let (mut first, mut third) = (frames.wait(1), frames.wait(3));
        frames.handed_back(1, None, 0.1012);
        assert!(frames.refreshed(0.1007));
        assert_eq!(told(&mut first), None, "the tick after it ran for a refresh before it");
        assert!(frames.refreshed(0.1173), "the third is still waited for");
        assert_eq!(told(&mut first), Some(true));

        frames.handed_back(2, None, 0.1190);
        frames.handed_back(3, None, 0.1352);
        assert!(frames.refreshed(0.1340));
        assert_eq!(told(&mut third), None, "a frame handed back after the refresh waits for the next");
        assert!(!frames.refreshed(0.1507), "and nothing waits once it's on screen");
        assert_eq!(told(&mut third), Some(true));
    }

    #[test]
    fn on_a_display_known_to_time_frames_one_handed_back_with_no_time_tells_nothing() {
        let frames = frames_on(0x5E1F_0003);
        let mut first = frames.wait(1);
        frames.handed_back(1, None, 0.10);
        timed(&frames_on(0x5E1F_0003), 7, 0.11);
        frames.refreshed(0.12);
        assert_eq!(told(&mut first), None, "the display timed another window's frame");

        let mut second = frames.wait(2);
        frames.handed_back(2, None, 0.13);
        frames.refreshed(0.14);
        assert_eq!(told(&mut second), None);
        timed(&frames, 2, 0.15);
        assert_eq!((told(&mut first), told(&mut second)), (Some(true), Some(true)));

        let other = frames_on(0x5E1F_0004);
        let mut elsewhere = other.wait(1);
        other.handed_back(1, None, 0.16);
        other.refreshed(0.17);
        assert_eq!(told(&mut elsewhere), Some(true), "another display isn't known to time frames");
    }

    #[test]
    fn a_wait_is_cancelled_when_the_window_closes() {
        let frames = frames_on(0x5E1F_0005);
        let mut wait = frames.wait(1);
        drop(frames);
        assert_eq!(told(&mut wait), Some(false));
    }
}
