//! A GPUI window's `NSWindow`, for what GPUI doesn't do with it: fitting a window to its content
//! from the corner it keeps, where GPUI's resize keeps the bottom left, as `AppKit` does; making
//! a floating window one and showing it as the child of the window it belongs to; taking a
//! floating one's frame off; and its traffic lights (`traffic_lights.rs`).

use gpui_kit::{AnyWindowHandle, App, AsyncApp, Pixels, Size, Window};
use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSViewLayerContentsPlacement, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::popup::Corner;

/// Makes `window`'s content `extent`, `corner` staying where it is; false when it has no
/// `NSWindow`, as a test's window hasn't. The frame changes once the app is free of the update
/// asking for it: `AppKit` tells GPUI of a resize as it happens, which can't be heard mid-update.
///
/// The frame GPUI drew last is the old size. GPUI keeps it at the view's top left until its
/// next frame, which comes late while the app is busy; stretched to the new size, as Core
/// Animation would have it, a launcher whose rows come and go showed its field squashed. So the
/// frame is pinned to the kept corner, which a view laid out from that corner shows right, and
/// drawn again at the new size before the resize reaches the screen, in the same Core Animation
/// transaction (`gpui_macos::FrameAtOnce`).
pub fn fit(window: &Window, extent: Size<Pixels>, corner: Corner, cx: &mut App) -> bool {
    let Some(view) = gpui_view(window) else {
        return false;
    };
    let Some(ns_window) = view.window() else {
        return false;
    };
    let Some(at_once) = gpui_macos::FrameAtOnce::of(window) else {
        return false;
    };
    view.setLayerContentsPlacement(match (corner.top, corner.left) {
        (true, true) => NSViewLayerContentsPlacement::TopLeft,
        (true, false) => NSViewLayerContentsPlacement::TopRight,
        (false, true) => NSViewLayerContentsPlacement::BottomLeft,
        (false, false) => NSViewLayerContentsPlacement::BottomRight,
    });
    let (width, height) = (
        f64::from(extent.width.as_f32()),
        f64::from(extent.height.as_f32()),
    );
    cx.spawn(async move |_: &mut AsyncApp| {
        let frame = ns_window.frame();
        let content = ns_window.contentRectForFrameRect(frame);
        let mut fitted = frame;
        fitted.size.width = width + frame.size.width - content.size.width;
        fitted.size.height = height + frame.size.height - content.size.height;
        if corner.top {
            fitted.origin.y = frame.origin.y + frame.size.height - fitted.size.height;
        }
        if !corner.left {
            fitted.origin.x = frame.origin.x + frame.size.width - fitted.size.width;
        }
        ns_window.setFrame_display(fitted, true);
        at_once.draw();
    })
    .detach();
    true
}

/// Has GPUI draw `window` once the app is free of the update asking for it, rather than at the
/// screen's next refresh, presenting the frame in the Core Animation transaction a native
/// view's move commits in (`gpui_macos::FrameAtOnce`): what GPUI draws and the view land on
/// screen together. For a frame that moves a native view against GPUI's own content, as a
/// pane's edge dragged along a native page, which a person drives; a window drawn at the
/// screen's refresh presents by itself, a refresh or two apart from the view.
#[cfg(not(test))]
pub fn draw_in_transaction(window: &Window, cx: &mut App) {
    thread_local! {
        /// Whether a draw is asked for and not yet made: a drag's moves, and the pages it
        /// resizes, come faster than frames, and one draw shows them all.
        static ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if ASKED.get() {
        return;
    }
    let Some(at_once) = gpui_macos::FrameAtOnce::of(window) else {
        return;
    };
    ASKED.set(true);
    cx.spawn(async move |_: &mut AsyncApp| {
        ASKED.set(false);
        at_once.draw();
    })
    .detach();
}

/// Takes the frame macOS gives `window`, a floating one being opened, whose rounded edge and rim
/// are drawn round the whole rectangle whatever is in it: what GPUI draws in it is then all there
/// is, a callout's arrow or corners rounder than the frame's, and macOS draws the shadow round
/// that. Done once the app is free of the update asking for it: `AppKit` makes the window's frame
/// anew, telling GPUI of what changes with it as it happens, which can't be heard mid-update.
/// Nothing where the window has no `NSWindow`, as a test's hasn't.
pub fn borderless(window: &Window, cx: &mut App) {
    use objc2_app_kit::NSWindowStyleMask;

    let Some(ns_window) = ns_window(window) else {
        return;
    };
    cx.spawn(async move |_: &mut AsyncApp| {
        ns_window.setStyleMask(NSWindowStyleMask::Borderless);
        ns_window.setHasShadow(true);
        ns_window.invalidateShadow();
    })
    .detach();
}

/// Has macOS work out `window`'s shadow and edge again from what's drawn in it by now. It works
/// them out from a see-through window's content once, as the window first shows, and keeps them
/// until a resize: drawn before the content had settled, the edge along the window's foot came
/// out ragged, patches of the desktop's blur where the rim should be. So it's asked again once
/// the first frames are in, and once more after, for what comes late.
pub fn refresh_edge(window: AnyWindowHandle, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        for wait in [100, 400, 1000] {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(wait))
                .await;
            let refreshed = window.update(cx, |_, window, _| {
                if let Some(ns_window) = ns_window(window) {
                    ns_window.invalidateShadow();
                }
            });
            if refreshed.is_err() {
                return;
            }
        }
    })
    .detach();
}

/// Shows `window`, one of Koyo's floating windows opened off the screen, as the child of `over`,
/// the window it belongs to (`koyo_seam::windows::adopt`): on `over`'s Space alone, in front of
/// it and moving with it, without giving it the keyboard.
pub fn show(window: &Window, over: &NSWindow) {
    if let Some(ns_window) = ns_window(window) {
        // SAFETY: two live windows, on the main thread, where GPUI's windows are.
        unsafe {
            koyo_seam::windows::adopt(
                Retained::as_ptr(&ns_window).cast_mut().cast(),
                std::ptr::from_ref(over).cast_mut().cast(),
            );
        }
    }
}

/// Whether Koyo is the app in front, the one the person's keyboard goes to.
#[cfg(not(test))]
pub fn app_in_front() -> bool {
    objc2::MainThreadMarker::new()
        .is_some_and(|main| objc2_app_kit::NSApplication::sharedApplication(main).isActive())
}

/// Makes `window` one of Koyo's floating windows, as the native layer has them
/// (`koyo_seam::windows::float`), before it's ever on the screen: a level under the menus', on
/// no Space but the one of the window it's shown over ([`show`]), and unseen while Koyo isn't the
/// app in front.
pub fn float_on_its_space(window: &Window) {
    if let Some(ns_window) = ns_window(window) {
        // SAFETY: a live window, on the main thread, where GPUI's windows are.
        unsafe { koyo_seam::windows::float(Retained::as_ptr(&ns_window).cast_mut().cast()) };
    }
}

/// Takes `window`, a floating window of Koyo's that's closing, off the screen now
/// (`koyo_seam::windows::dismiss`).
pub fn dismiss(window: &NSWindow) {
    // SAFETY: a live window, on the main thread.
    unsafe { koyo_seam::windows::dismiss(std::ptr::from_ref(window).cast_mut().cast()) };
}

/// Where the point `at` of `window`, counted from its top left, is on the screen: in points
/// from the main screen's bottom left, as `AppKit` counts them. None for a test's window.
pub fn on_screen(window: &Window, at: gpui_kit::Point<Pixels>) -> Option<[f64; 2]> {
    let view = gpui_view(window)?;
    let ns_window = view.window()?;
    let points = |pixels: Pixels| f64::from(f32::from(pixels));
    let in_view = objc2_foundation::NSPoint::new(points(at.x), view.frame().size.height - points(at.y));
    let on_screen = ns_window.convertPointToScreen(view.convertPoint_toView(in_view, None));
    Some([on_screen.x, on_screen.y])
}

/// The `NSWindow` GPUI draws `window` in; none for a test's window.
pub(crate) fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    gpui_view(window)?.window()
}

/// The view GPUI draws `window` in, its layer GPUI's; none for a test's window.
pub(crate) fn gpui_view(window: &Window) -> Option<Retained<NSView>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    // SAFETY: an `AppKit` handle's view is the view GPUI draws in, which `AppKit` keeps for as
    // long as the window is open, and the window is open while it's being drawn in.
    let view: &NSView = unsafe { appkit.ns_view.cast().as_ref() };
    Some(Retained::from(view))
}
