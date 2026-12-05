//! The app's window of a test's, off every screen so nothing shows on the person's, and the
//! pages shown in it as Koyo shows a pane's page: each in a view of its own, over what was there
//! before, and let go of as its tab is left. What a page's view shows there is read off its
//! compositor's layer ([`Looks`]).

use std::cell::RefCell;
use std::sync::mpsc;
use std::time::Duration;

use koyo_browser_host::{embedded, native};
use koyo_browser_ipc::PaneId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, ns_string};
use objc2_quartz_core::CAMediaTiming as _;

use crate::bubbles::made;

/// How large the window is, and each page shown in it.
pub const SIZE: NSSize = NSSize::new(400., 300.);

/// The app's window and the views its pages are shown in, by pane.
type Shown = (Retained<NSWindow>, Vec<(PaneId, Retained<NSView>)>);

thread_local! {
    /// The app's window while a test has it, on the main thread.
    static WINDOW: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

/// Runs `test` with the app's window there, and takes the window down after it.
pub fn within(test: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    on_main(|main| {
        let window = made(main, SIZE);
        window.orderBack(None);
        WINDOW.with(|kept| kept.replace(Some((window, Vec::new()))));
        Ok(())
    })?;
    let outcome = test();
    on_main(|_| {
        let (window, places) = WINDOW.with(RefCell::take).ok_or("no app's window")?;
        for (pane, place) in &places {
            native::release(*pane, place);
        }
        window.orderOut(None);
        Ok(())
    })?;
    outcome
}

/// What the views of a page in the window show, as their layers say, which agree.
#[derive(Debug, PartialEq)]
pub struct Looks {
    /// The layer's opacity, as it's set: 0 shows nothing.
    pub opacity: f32,
    /// How long, in seconds, it fades in over, while it does.
    pub fading_in_over: Option<f64>,
}

/// Shows `pane`'s page in the window, over what it shows already, as a tab come to is drawn
/// where the one left was.
pub fn show(pane: PaneId) -> Result<(), String> {
    on_main(move |main| put(main, pane))
}

/// Shows `pane`'s page as [`show`] does, and says what its view shows as it's put there, in
/// the same turn of the main thread, before the engine can say anything of it.
pub fn show_looking(pane: PaneId) -> Result<Looks, String> {
    on_main(move |main| {
        put(main, pane)?;
        look(pane)
    })
}

/// Shows `pane`'s page and lets go of it in the same turn of the main thread: shown and hidden
/// again before a frame of it can come on screen.
pub fn glimpse(pane: PaneId) -> Result<(), String> {
    on_main(move |main| {
        put(main, pane)?;
        take(pane)
    })
}

/// Lets go of `pane`'s page, as the pane drawing it does once another tab is picked.
pub fn leave(pane: PaneId) -> Result<(), String> {
    on_main(move |_| take(pane))
}

/// What the view of `pane`'s page shows where the window shows it last.
pub fn looks(pane: PaneId) -> Result<Looks, String> {
    on_main(move |_| look(pane))
}

fn put(main: MainThreadMarker, pane: PaneId) -> Result<(), String> {
    WINDOW.with(|kept| {
        let mut kept = kept.borrow_mut();
        let (window, places) = kept.as_mut().ok_or("no app's window")?;
        let content = window.contentView().ok_or("the app's window has no view")?;
        let place = NSView::initWithFrame(main.alloc(), NSRect::new(NSPoint::ZERO, SIZE));
        content.addSubview(&place);
        native::place(pane, &place, &content, NSRect::new(window.frame().origin, SIZE));
        places.push((pane, place));
        Ok(())
    })
}

fn take(pane: PaneId) -> Result<(), String> {
    WINDOW.with(|kept| {
        let mut kept = kept.borrow_mut();
        let (_, places) = kept.as_mut().ok_or("no app's window")?;
        for (_, place) in places.extract_if(.., |(shown, _)| *shown == pane) {
            native::release(pane, &place);
            place.removeFromSuperview();
        }
        Ok(())
    })
}

fn look(pane: PaneId) -> Result<Looks, String> {
    WINDOW.with(|kept| {
        let kept = kept.borrow();
        let (_, places) = kept.as_ref().ok_or("no app's window")?;
        let (_, place) = places.iter().rfind(|(shown, _)| *shown == pane).ok_or("the page isn't shown")?;
        let look = |name: &std::ffi::CStr| {
            let view = native::find_view(place, name).ok_or("no view of the page where it's shown")?;
            let layer = view.layer().ok_or("the page's view has no layer")?;
            // SAFETY: `opacity` is a key layers animate, on the main thread.
            let fading = unsafe { layer.animationForKey(ns_string!("opacity")) };
            Ok::<_, String>(Looks {
                opacity: layer.opacity(),
                fading_in_over: fading.map(|fade| fade.duration()),
            })
        };
        let (compositor, web) = (look(c"ViewsCompositorSuperview")?, look(c"WebContentsViewCocoa")?);
        if compositor == web { Ok(compositor) } else { Err(format!("the page's views look apart: {compositor:?}, {web:?}")) }
    })
}

/// Runs `work` on the main thread, and waits for what it comes to.
pub fn on_main<T: Send + 'static>(
    work: impl FnOnce(MainThreadMarker) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (done, said) = mpsc::channel();
    embedded::on_main(move || {
        let outcome = MainThreadMarker::new().ok_or_else(|| "not on the main thread".to_owned()).and_then(work);
        let _ = done.send(outcome);
    });
    said.recv_timeout(Duration::from_secs(10))
        .map_err(|error| format!("the main thread didn't answer: {error}"))?
}
