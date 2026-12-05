//! A page's views in a pane show nothing until a frame of the page is on screen, then fade in
//! (`docs/native-pages.md` 5). What hides them is their alpha (`alphaValue`), which `AppKit`
//! gives the layer each one has or is made, and their layers fade in: both views, the compositor's, which holds the page's frames, and the
//! web contents' over it, which Chromium paints the page's background colour in as the page is
//! shown, white for most pages, before its frame is on screen. Chromium judges a page shown or
//! hidden by its view's window and hidden ancestors alone, never by opacity
//! (`updateWebContentsVisibility` in `web_contents_view_cocoa.mm`), so a page hidden this way is
//! shown to the engine all the same, and draws.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_foundation::{NSNumber, ns_string};
use objc2_quartz_core::{CABasicAnimation, CAMediaTiming, CAMediaTimingFunction, CATransaction};

thread_local! {
    /// How long a page's view fades in over, in milliseconds, as the app last said
    /// ([`koyo_browser_ipc::AppRequest::FadeIn`]). Until it says, a page shows at once.
    static FADE_MS: Cell<u32> = const { Cell::new(0) };
}

/// The app says how long a page's view fades in over.
pub(crate) fn fade_in_over(ms: u32) {
    FADE_MS.set(ms);
}

/// A page's `views`, compositor first, show nothing from the next frame Core Animation commits,
/// the one they go into their pane in, and stop fading in if they were. The views keep it, not
/// their layers: a view out of every window has no layer, and one going into a window isn't
/// always given one before the frame it's first on screen in, so a hidden layer set as it went
/// in showed the page's white for that frame, as recorded on the owner's screen (2026-12-05).
/// `AppKit` makes a view's layer with the view's alpha whenever it makes one.
pub(super) fn hide(views: [&NSView; 2]) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    for view in views {
        if let Some(layer) = view.layer() {
            layer.removeAnimationForKey(ns_string!("opacity"));
        }
        view.setAlphaValue(0.);
    }
    CATransaction::commit();
}

/// A page's `views` leave the screen at once, ahead of leaving the window they're in. Chromium,
/// told a page is hidden as its views leave their window, drops its frame and paints the page's
/// background, white for most pages, in its own process, which can reach the screen before the
/// app's next commit does: a white frame of the page leaving, recorded on the owner's screen on
/// 2026-12-05. So the views go to opacity 0 and the change is sent to the screen now
/// (`CATransaction::flush`), before Chromium is told anything.
pub(super) fn vanish(views: [&NSView; 2]) {
    hide(views);
    CATransaction::flush();
}

/// A page's `views` show again, together: faded in from nothing with a cubic ease out over the
/// length the app gave where a pane draws them (`in_pane`), else at once, as no one sees them.
pub(super) fn reveal(views: [&NSView; 2], in_pane: bool) {
    let ms = FADE_MS.get();
    let fade = (in_pane && ms > 0).then(|| fade_in(ms));
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    for view in views {
        view.setAlphaValue(1.);
        if let (Some(fade), Some(layer)) = (&fade, view.layer()) {
            layer.addAnimation_forKey(fade, Some(ns_string!("opacity")));
        }
    }
    CATransaction::commit();
}

/// A layer's fade in from nothing over `ms` milliseconds, with a cubic ease out; each layer it's
/// added to takes a copy.
fn fade_in(ms: u32) -> Retained<CABasicAnimation> {
    let fade = CABasicAnimation::animationWithKeyPath(Some(ns_string!("opacity")));
    let (from, to) = (NSNumber::new_f32(0.), NSNumber::new_f32(1.));
    // SAFETY: `opacity` animates between numbers, which these are.
    unsafe {
        fade.setFromValue(Some(&from));
        fade.setToValue(Some(&to));
    }
    fade.setDuration(f64::from(ms) / 1000.);
    fade.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(0.33, 1., 0.68, 1.)));
    fade
}
