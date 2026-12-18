//! Where a window is on the screen, and moving one there, in points from the main screen's top
//! left, a rectangle's origin at its top left as GPUI has it: `AppKit` counts from the main
//! screen's bottom left instead. And a window seen or unseen while it still draws, for one that
//! opens behind what flies over the app's windows (`shell/flight.rs`). None of it applies to a
//! test's window, which has no `NSWindow`.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{App, AsyncApp, Bounds, Pixels, Point, Window, point, px, size};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSScreen, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, ns_string};

use super::window::gpui_view;

/// The main screen's height, which turns `AppKit`'s heights into ones from the top.
fn main_height() -> Option<f64> {
    let main = MainThreadMarker::new()?;
    Some(NSScreen::screens(main).firstObject()?.frame().size.height)
}

/// `rect`, as `AppKit` has it, from the main screen's top left.
fn from_top(rect: NSRect, main: f64) -> Bounds<Pixels> {
    let points = |value: f64| px(value as f32);
    Bounds::new(
        point(
            points(rect.origin.x),
            points(main - rect.origin.y - rect.size.height),
        ),
        size(points(rect.size.width), points(rect.size.height)),
    )
}

/// `bounds`, from the main screen's top left, as `AppKit` has it.
fn from_bottom(bounds: Bounds<Pixels>, main: f64) -> NSRect {
    let points = |pixels: Pixels| f64::from(f32::from(pixels));
    let (width, height) = (points(bounds.size.width), points(bounds.size.height));
    NSRect::new(
        NSPoint::new(
            points(bounds.origin.x),
            main - points(bounds.origin.y) - height,
        ),
        NSSize::new(width, height),
    )
}

/// Where `window`'s frame is on the screen.
pub fn frame(window: &NSWindow) -> Option<Bounds<Pixels>> {
    Some(from_top(window.frame(), main_height()?))
}

/// Where the point `at` of `window`, from its top left, is on the screen.
pub fn point_of(window: &Window, at: Point<Pixels>) -> Option<Point<Pixels>> {
    let view = gpui_view(window)?;
    let ns_window = view.window()?;
    let points = |pixels: Pixels| f64::from(f32::from(pixels));
    let in_view = NSPoint::new(points(at.x), view.frame().size.height - points(at.y));
    let on_screen = ns_window.convertPointToScreen(view.convertPoint_toView(in_view, None));
    Some(point(
        px(on_screen.x as f32),
        px((main_height()? - on_screen.y) as f32),
    ))
}

/// A screen, for a window to be placed on: its display's ID, as GPUI's are on macOS, its frame,
/// and the part of it windows fill, the menu bar and the Dock left out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub display: u32,
    pub frame: Bounds<Pixels>,
    pub fills: Bounds<Pixels>,
}

/// The screen the point `at` on the screen is on, or the main one when it's on none.
pub fn screen_at(at: Point<Pixels>) -> Option<Screen> {
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    let main = screens.firstObject()?.frame().size.height;
    let all: Vec<Screen> = (screens.iter())
        .filter_map(|screen| {
            Some(Screen {
                display: number(&screen)?,
                frame: from_top(screen.frame(), main),
                fills: from_top(screen.visibleFrame(), main),
            })
        })
        .collect();
    let under = all.iter().find(|screen| screen.frame.contains(&at));
    under.or_else(|| all.first()).copied()
}

/// The display ID of `screen`, as its `NSScreenNumber`, which GPUI's display IDs are on macOS.
pub fn number(screen: &NSScreen) -> Option<u32> {
    let value = (screen.deviceDescription()).objectForKey(ns_string!("NSScreenNumber"))?;
    Some(value.downcast::<NSNumber>().ok()?.unsignedIntValue())
}

/// Where the rectangle `bounds` of `window`, from its top left, is on the screen.
pub fn bounds_of(window: &Window, bounds: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    Some(Bounds::new(point_of(window, bounds.origin)?, bounds.size))
}

/// Moves `window` to `frame` once the app is free of the update asking: `AppKit` tells GPUI of a
/// move as it happens, which can't be heard mid-update. Asked again before then, as a card
/// following the pointer is, it goes only where it was asked last, once.
#[derive(Clone)]
pub struct Mover {
    window: Retained<NSWindow>,
    due: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Mover {
    pub fn new(window: Retained<NSWindow>) -> Self {
        Mover {
            window,
            due: Rc::default(),
        }
    }

    pub fn place(&self, frame: Bounds<Pixels>, cx: &mut App) {
        if self.due.replace(Some(frame)).is_some() {
            return;
        }
        let mover = self.clone();
        cx.spawn(async move |_: &mut AsyncApp| {
            let (Some(frame), Some(main)) = (mover.due.take(), main_height()) else {
                return;
            };
            mover
                .window
                .setFrame_display(from_bottom(frame, main), false);
        })
        .detach();
    }
}

/// Shows `window` unseen, in front with the keyboard: it's on the screen and draws as any window
/// does, macOS counting it seen, but it's see-through and the pointer goes through it, as a
/// window that opens behind what flies over the app's windows is until that lands ([`seen`]). It
/// takes the keyboard at once, as the recording's window does the moment its tab is let go.
pub fn unseen(window: &NSWindow) {
    window.setAlphaValue(0.);
    window.setIgnoresMouseEvents(true);
    window.makeKeyAndOrderFront(None);
}

/// Has `window`, shown [`unseen`], seen as any window is.
pub fn seen(window: &NSWindow) {
    window.setAlphaValue(1.);
    window.setIgnoresMouseEvents(false);
}

/// Makes `window` an overlay over the app's windows, which the pointer goes through
/// (`koyo_seam::windows::overlay`), with no frame of its own: GPUI gives a window with no title
/// bar a titled one, whose rim macOS draws round the whole see-through window. Done once the app
/// is free of the update that opened it: `AppKit` tells GPUI of what changes with a window's frame
/// as it happens, which can't be heard mid-update.
pub fn overlay(window: &NSWindow) {
    window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
    // SAFETY: a live window, on the main thread, where GPUI's windows are.
    unsafe { koyo_seam::windows::overlay(std::ptr::from_ref(window).cast_mut().cast()) };
}

/// Shows `window` over the others without giving it the keyboard.
pub fn order_front(window: &NSWindow) {
    window.orderFront(None);
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::{from_bottom, from_top};

    #[test]
    fn a_frame_from_the_top_is_the_same_frame_from_the_bottom() {
        let frame = Bounds::new(point(px(40.), px(100.)), size(px(300.), px(200.)));
        let flipped = from_bottom(frame, 900.);
        assert!(
            (flipped.origin.y - 600.).abs() < f64::EPSILON,
            "900 - 100 - 200"
        );
        assert_eq!(from_top(flipped, 900.), frame);
    }
}
