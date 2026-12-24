//! The system's menu of what shares something, a page's address or a picture's file: `AppKit`'s own
//! (`NSSharingServicePicker`), opened beside what was clicked. Nothing is shared where no person is:
//! in tests and the visual check.

use std::path::PathBuf;

use gpui_kit::{App, Bounds, Pixels, Window};
use objc2::AnyThread as _;
use objc2_app_kit::NSSharingServicePicker;
use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};

use super::window::gpui_view;

/// What's shared.
pub enum Shared {
    Address(String),
    File(PathBuf),
}

/// Which side of what was clicked the menu opens on, where it has the room.
#[derive(Clone, Copy)]
pub enum Side {
    Above,
    Below,
}

/// Opens the menu of what shares `shared`, on `side` of `beside`, where the page laid it out, once
/// what asked for it is over: the menu keeps the app until it's closed.
pub fn share(shared: Shared, beside: Bounds<Pixels>, side: Side, window: &Window, cx: &mut App) {
    let Some(view) = gpui_view(window) else {
        return;
    };
    let url = match shared {
        Shared::Address(address) => NSURL::URLWithString(&NSString::from_str(&address)),
        Shared::File(path) => {
            let path = NSString::from_str(&path.to_string_lossy());
            Some(NSURL::fileURLWithPath(&path))
        }
    };
    let Some(url) = url.filter(|_| !cfg!(any(test, feature = "visual-check"))) else {
        return;
    };
    let points = |pixels: Pixels| f64::from(f32::from(pixels));
    let place = NSRect::new(
        NSPoint::new(points(beside.left()), view.frame().size.height - points(beside.bottom())),
        NSSize::new(points(beside.size.width), points(beside.size.height)),
    );
    let edge = match side {
        Side::Above => NSRectEdge::MaxY,
        Side::Below => NSRectEdge::MinY,
    };
    cx.spawn(async move |_| {
        let items = NSArray::from_slice(&[url.as_ref()]);
        // SAFETY: a URL is something the picker takes.
        let picker = unsafe {
            NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items)
        };
        picker.showRelativeToRect_ofView_preferredEdge(place, &view, edge);
    })
    .detach();
}
