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
// Metal says so only of a frame presented in a run of them: the first two or three a window
// presents after its links rested reach the screen and are never told. So while the app waits,
// the window presents its layer again at each update of its link (`metal_frame`), and the
// links run on, until a frame is told: three to five frames in, 100 ms or so after the frame
// waited for was drawn, where that frame itself took about 50 to show.

use std::rc::Rc;
use std::sync::Arc;

use futures::channel::oneshot;
use objc2::runtime::AnyObject;
use parking_lot::Mutex;
use raw_window_handle as rwh;

use crate::renderer;
use crate::window::{MacWindowState, get_window_state};

/// The frames a window's own layer was presented, by the renderer's count of them: the last
/// one known to be on screen, and who waits for a later one.
#[derive(Default)]
pub(crate) struct ShownFrames(Mutex<Shown>);

#[derive(Default)]
struct Shown {
    last: u64,
    waiting: Vec<(u64, oneshot::Sender<()>)>,
}

impl ShownFrames {
    /// The frames `renderer`, a window's own, presents from now on.
    pub(crate) fn of(renderer: &mut renderer::Renderer) -> Arc<Self> {
        let frames = Arc::new(Self::default());
        let told = frames.clone();
        renderer.tell_shown(Arc::new(move |frame| told.shown(frame)));
        frames
    }

    /// `frame` is on screen, and so is all that waited for it or an earlier one: a frame Core
    /// Animation dropped for a later one is never told. Called on Metal's thread.
    fn shown(&self, frame: u64) {
        let mut shown = self.0.lock();
        shown.last = shown.last.max(frame);
        let last = shown.last;
        let (ready, waiting) = std::mem::take(&mut shown.waiting)
            .into_iter()
            .partition(|(awaited, _)| *awaited <= last);
        shown.waiting = waiting;
        drop(shown);
        for (_, tell) in ready {
            tell.send(()).ok();
        }
    }

    /// Whether anything waits for a frame to be on screen.
    pub(crate) fn awaited(&self) -> bool {
        !self.0.lock().waiting.is_empty()
    }

    /// Resolves once `frame` is on screen, at once if it is, and is cancelled when the window
    /// closes before.
    fn wait(&self, frame: u64) -> oneshot::Receiver<()> {
        let (tell, told) = oneshot::channel();
        let mut shown = self.0.lock();
        if frame <= shown.last {
            tell.send(()).ok();
        } else {
            shown.waiting.push((frame, tell));
        }
        told
    }
}

/// Koyo: resolves once the frame `window` drew last is on screen: the one its layer was
/// presented last or, where GPUI has drawn since and not presented, or the layer still waits
/// for a drawable to draw it into, the next. Cancelled when the window closes first. None for
/// a window `AppKit` doesn't draw, as a test's.
pub fn drawn_frame_shown(window: &gpui::Window) -> Option<oneshot::Receiver<()>> {
    let window_state = state_of(window)?;
    let state = window_state.lock();
    let awaited = window.frame_awaits_presenting() || state.fast_composition.awaits_drawable();
    Some(state.frames_shown.wait(state.renderer.presented() + u64::from(awaited)))
}

/// Koyo: resolves once a frame `window` presents from now on is on screen, whatever it draws.
/// What the app changed in the window's native views before asking is on screen by then: Core
/// Animation shows such a change at a refresh soon after, and a frame no sooner than the
/// refresh after it's presented. Cancelled and none as [`drawn_frame_shown`] is.
pub fn next_frame_shown(window: &gpui::Window) -> Option<oneshot::Receiver<()>> {
    let window_state = state_of(window)?;
    let state = window_state.lock();
    Some(state.frames_shown.wait(state.renderer.presented() + 1))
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

    #[test]
    fn a_frame_is_awaited_until_it_or_a_later_one_is_on_screen() {
        let frames = ShownFrames::default();
        let mut first = frames.wait(1);
        let mut third = frames.wait(3);
        assert_eq!(told(&mut frames.wait(0)), Some(true), "nothing presented is nothing to wait for");
        assert_eq!((told(&mut first), told(&mut third)), (None, None));

        frames.shown(2);
        assert_eq!(told(&mut first), Some(true), "a frame dropped for a later one shown counts");
        assert_eq!(told(&mut third), None);
        assert_eq!(told(&mut frames.wait(2)), Some(true), "a frame on screen is told at once");

        frames.shown(1);
        assert_eq!(told(&mut third), None, "an earlier frame told late changes nothing");
        assert!(frames.awaited(), "the window presents on while a frame is waited for");
        frames.shown(3);
        assert_eq!(told(&mut third), Some(true));
        assert!(!frames.awaited());
    }

    #[test]
    fn a_wait_is_cancelled_when_the_window_closes() {
        let frames = ShownFrames::default();
        let mut wait = frames.wait(1);
        drop(frames);
        assert_eq!(told(&mut wait), Some(false));
    }
}
