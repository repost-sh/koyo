//! A picture of a whole window, for what flies over the app's windows as the window opens out of
//! a card or shrinks back into its row (`shell/flight.rs`): taken as a tab's is, the renderer
//! shrinking what the window draws into a surface of the window's own shape, once, as it's asked
//! for. macOS's traffic lights aren't in it: `AppKit` draws them (`flight/look.rs`).

use std::collections::HashMap;

use gpui_apple::metal_renderer::set_surface_capture;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Global, IntoElement, Pixels, Styled as _, Window, canvas, point,
    px,
};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

use super::Picture;

/// The longest side a window's picture has, in pixels: a large window's is shrunk to it.
const LONGEST: f32 = 2400.;

/// A window's picture being taken: what takes it, over all of the window.
struct Taking {
    taker: CFRetained<CVPixelBuffer>,
    bounds: Bounds<Pixels>,
}

/// The windows whose pictures are being taken.
#[derive(Default)]
struct Takings(HashMap<AnyWindowHandle, Taking>);

impl Global for Takings {}

/// Has `window`'s picture taken with its next frame: `taken` has it the frame after, which is
/// once it's been taken. False, and `taken` never has it, if the system gives no surface for it.
pub(in crate::shell) fn take(
    window: &mut Window,
    taken: impl FnOnce(CFRetained<CVPixelBuffer>, &mut Window, &mut App) + 'static,
    cx: &mut App,
) -> bool {
    let size = window.viewport_size();
    let scale = window.scale_factor();
    let longest = f32::from(size.width.max(size.height)) * scale;
    let shrink = (LONGEST / longest).min(1.) * scale;
    let Some(picture) = Picture::sized(
        pixels(f32::from(size.width) * shrink),
        pixels(f32::from(size.height) * shrink),
    ) else {
        return false;
    };
    set_surface_capture(&picture.taker, 1);
    let open = cx.windows();
    let takings = &mut cx.default_global::<Takings>().0;
    takings.retain(|window, _| open.contains(window));
    let bounds = Bounds::new(point(px(0.), px(0.)), size);
    let taking = Taking {
        taker: picture.taker,
        bounds,
    };
    takings.insert(window.window_handle(), taking);
    let shown = picture.shown;
    window.refresh();
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            cx.default_global::<Takings>()
                .0
                .remove(&window.window_handle());
            taken(shown, window, cx);
        });
    });
    true
}

/// `points` as a whole number of pixels, at least one.
fn pixels(points: f32) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a window's side, positive and far under u32's reach, rounded"
    )]
    let pixels = points.round().max(1.) as u32;
    pixels
}

/// What takes a window's picture as it's asked for: painted from the window's root, all over it,
/// drawing nothing.
pub(in crate::shell) fn taker() -> impl IntoElement {
    let paint = |_: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
        let takings = cx.try_global::<Takings>();
        let Some(taking) = takings.and_then(|takings| takings.0.get(&window.window_handle()))
        else {
            return;
        };
        let (bounds, taker) = (taking.bounds, taking.taker.clone());
        window.paint_surface(bounds, taker);
    };
    canvas(|_, _, _| (), paint).absolute().size_0()
}
