//! A view in a native surface of GPUI's window composition: put where the page lays it out,
//! shown only as far as the page shows it, and taken out of the window with the page.

use std::cell::Cell;

use gpui_kit::{
    AnyWindowHandle, App, Bounds, Corners, DevicePixels, Pixels,
    PlatformSurfaceAttachment, Size, Window, WindowCompositionSurface, point,
};
use objc2::Message as _;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CACornerMask;

pub struct Surface {
    window: AnyWindowHandle,
    /// The composition's surface the view is in.
    composited: WindowCompositionSurface,
    view: Retained<NSView>,
    /// Where the surface was last put, in the window's size then: it's measured from the
    /// window's bottom. With `visible` and `frame`, so a frame that moves nothing tells
    /// `AppKit` nothing.
    placed: Cell<Option<(Bounds<DevicePixels>, Size<Pixels>)>>,
    /// Whether the surface was last shown.
    visible: Cell<Option<bool>>,
    /// Where the view was last put in its surface.
    frame: Cell<Option<NSRect>>,
    /// Whether what of the view lies outside the clip it's placed in is cut off: so for a page,
    /// but not for glass, which draws past its frame and fades out before it'd be cut
    /// (`Surface::unclipped`).
    clips: bool,
    /// Which of the view's corners its layer was last rounded at, and by how much.
    #[cfg_attr(test, expect(dead_code, reason = "a page's view is what's rounded, and tests show none"))]
    rounded: Cell<Option<(Corners<bool>, f64)>>,
}

impl Surface {
    /// `view` in a native surface of `window`'s composition, taking the pointer over it as
    /// `AppKit` hands it out. Fails where the window can't host a native view, as a test's
    /// can't.
    pub fn new(window: &Window, view: &NSView) -> Result<Surface, String> {
        Surface::hosting(window, view, true)
    }

    /// `view` in a native surface as `new` puts it, drawn whole wherever it's placed: its
    /// surface is over all of it and cuts nothing off, so what the view draws past its frame,
    /// as glass's rim and its swell as it's pressed do, shows.
    pub fn unclipped(window: &Window, view: &NSView) -> Result<Surface, String> {
        Surface::hosting(window, view, false)
    }

    fn hosting(window: &Window, view: &NSView, clips: bool) -> Result<Surface, String> {
        let composition = (window.enable_window_composition())
            .map_err(|error| format!("no window composition: {error:#}"))?;
        let surface = (composition.create_native_surface())
            .map_err(|error| format!("no native surface: {error:#}"))?;
        let container = (surface.platform_surface())
            .and_then(PlatformSurfaceAttachment::platform_handle)
            .ok()
            .and_then(|handle| handle.downcast::<usize>().ok());
        let Some(container) = container else {
            composition.remove_surface(surface.id()).ok();
            return Err("the native surface isn't an NSView".into());
        };
        // SAFETY: on macOS a native surface's handle is its container `NSView`, which the
        // surface keeps for as long as it lives; `Surface` holds the surface past this borrow.
        let container = unsafe { &*(*container as *const NSView) };
        container.addSubview(view);
        if !clips && let Some(layer) = container.layer() {
            layer.setMasksToBounds(false);
        }
        Ok(Surface {
            window: window.window_handle(),
            composited: surface,
            view: view.retain(),
            placed: Cell::new(None),
            visible: Cell::new(None),
            frame: Cell::new(None),
            clips,
            rounded: Cell::new(None),
        })
    }

    /// Puts the view over `bounds`, showing only what of it lies within `clip`, or with
    /// `Surface::unclipped`, all of it while any of it does.
    ///
    /// Called as the element the view belongs to is prepainted, with its hitboxes: once a
    /// frame is prepainted GPUI tells what of its own content the pointer is over, the
    /// window's native views being where they are by then, and paints the frame by it. A view
    /// placed later, as the frame is painted, is taken for where it was a frame before, until
    /// the pointer's next event (`docs/native-pages.md` 6). The prepaint it's placed in also
    /// says which side of GPUI's overlays the view stacks on, the root view's or a deferred
    /// element's.
    pub fn place(&self, bounds: Bounds<Pixels>, clip: Bounds<Pixels>, window: &Window) {
        let Ok(surface) = self.composited.platform_surface() else {
            return;
        };
        if bounds.intersect(&clip).is_empty() {
            self.show(surface, false);
            return;
        }
        let visible = if self.clips { bounds.intersect(&clip) } else { bounds };
        let scale = window.scale_factor();
        let device = visible.to_device_pixels(scale);
        let placed = Some((device, window.viewport_size()));
        if self.placed.replace(placed) != placed
            && let Err(error) = surface.set_bounds(device)
        {
            self.placed.set(None);
            log::warn!("couldn't place a native view: {error:#}");
            return;
        }
        self.show(surface, true);
        let from_device = |device: i32| f64::from(device) / f64::from(scale);
        let (left, top) = (
            from_device(device.origin.x.0),
            from_device(device.origin.y.0),
        );
        let height = from_device(device.size.height.0);
        let to_points = |pixels: Pixels| f64::from(f32::from(pixels));
        let (x, y) = (to_points(bounds.left()), to_points(bounds.top()));
        let (width, tall) = (to_points(bounds.size.width), to_points(bounds.size.height));
        let frame = NSRect::new(
            NSPoint::new(x - left, height - (y - top) - tall),
            NSSize::new(width, tall),
        );
        if self.frame.replace(Some(frame)) != Some(frame) {
            self.view.setFrame(frame);
        }
    }

    /// Rounds by `radius` those of the view's corners `corners` says. For a view that fills
    /// a rounded card to its corners: the card clips what GPUI draws in it, and a native
    /// view not at all.
    #[cfg_attr(test, expect(dead_code, reason = "a page's view is what's rounded, and tests show none"))]
    pub fn round(&self, corners: Corners<bool>, radius: f64) {
        let Some(layer) = self.view.layer() else {
            return;
        };
        let rounded = Some((corners, radius));
        if self.rounded.replace(rounded) == rounded {
            return;
        }
        let mask = [
            (corners.bottom_left, CACornerMask::LayerMinXMinYCorner),
            (corners.bottom_right, CACornerMask::LayerMaxXMinYCorner),
            (corners.top_left, CACornerMask::LayerMinXMaxYCorner),
            (corners.top_right, CACornerMask::LayerMaxXMaxYCorner),
        ]
        .into_iter()
        .filter(|(round, _)| *round)
        .fold(CACornerMask::empty(), |mask, (_, corner)| mask | corner);
        layer.setCornerRadius(radius);
        layer.setMaskedCorners(mask);
        layer.setMasksToBounds(!mask.is_empty());
    }

    /// Shows or hides the surface, unless it's so already.
    fn show(&self, surface: &dyn PlatformSurfaceAttachment, visible: bool) {
        if self.visible.replace(Some(visible)) != Some(visible)
            && let Err(error) = surface.set_visible(visible)
        {
            self.visible.set(None);
            log::warn!("couldn't show or hide a native view: {error:#}");
        }
    }

    /// Takes the view out of the window: at once from sight, and its surface once the window
    /// is free to change, the container going with the surface's last handle.
    pub fn remove(self, cx: &mut App) {
        self.view.removeFromSuperview();
        let Surface {
            window,
            composited: surface,
            ..
        } = self;
        cx.defer(move |cx| {
            let removed = window.update(cx, |_, window, _| {
                (window.enable_window_composition())
                    .and_then(|composition| composition.remove_surface(surface.id()))
            });
            if let Ok(Err(error)) = removed {
                log::warn!("couldn't remove a native view's surface: {error:#}");
            }
            drop(surface);
        });
    }
}

/// `bounds` with each edge on a whole point, for a view that has to be a whole number of
/// points in size and is shown as far as `clip` shows it. An edge that reaches the clip's goes
/// out to the next whole point, so the view covers all the clip shows there and the clip trims
/// what's over: rounded to the nearest, a pane's edge half a point in rounded inwards as often
/// as not, and what's drawn behind the view showed in that half point, a page's guessed canvas
/// a white line down its side (`docs/native-pages.md` 6). An edge within the clip, a device's
/// in responsive mode, goes to the nearest: a size that was whole stays what it was wherever it
/// starts.
pub fn on_whole_points(bounds: Bounds<Pixels>, clip: Bounds<Pixels>) -> Bounds<Pixels> {
    let edge = |at: Pixels, out: bool, down: bool| match (out, down) {
        (false, _) => at.round(),
        (true, true) => at.floor(),
        (true, false) => at.ceil(),
    };
    Bounds::from_corners(
        point(
            edge(bounds.left(), bounds.left() <= clip.left(), true),
            edge(bounds.top(), bounds.top() <= clip.top(), true),
        ),
        point(
            edge(bounds.right(), bounds.right() >= clip.right(), false),
            edge(bounds.bottom(), bounds.bottom() >= clip.bottom(), false),
        ),
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::on_whole_points;

    #[test]
    fn a_view_on_whole_points_covers_its_pane_and_keeps_a_device_whole() {
        let bounds = |x: f32, y: f32, w: f32, h: f32| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        let filling = |pane| on_whole_points(pane, pane);
        assert_eq!(filling(bounds(268., 40., 1644., 739.5)), bounds(268., 40., 1644., 740.));
        assert_eq!(filling(bounds(267.3, 40.4, 821.9, 515.2)), bounds(267., 40., 823., 516.));
        let pane = bounds(9.5, 44., 1000., 700.);
        let placed = filling(pane);
        assert!(placed.left() <= pane.left() && placed.right() >= pane.right());
        assert_eq!(placed, bounds(9., 44., 1001., 700.));
        let pane = bounds(0., 0., 1200., 1000.);
        for at in [0., 0.25, 0.5, 0.75] {
            let placed = on_whole_points(bounds(100. + at, 60. + at, 390., 844.), pane);
            assert_eq!(placed.size, size(px(390.), px(844.)), "from {at}");
        }
        let (above, below) = (bounds(0., 40., 800., 371.5), bounds(0., 411.5, 800., 300.));
        assert!(filling(above).bottom() >= above.bottom());
        assert!(filling(below).top() <= below.top());
    }
}
