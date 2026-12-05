//! Coming into focus (`docs/layout.md`, Coming into focus; `docs/native-pages.md` 5): what the
//! window shows anew, a tab in another's place or a page coming back, is blurred at first and
//! comes sharp over the settings' `focus_fade_ms`, fast at first and then settling.
//!
//! The blur is the renderer's (`set_surface_blur`): a buffer marked to blur, painted over what's
//! drawn, has what the frame holds under it drawn there blurred, as far as [`paint`] marks it at
//! each frame.

use std::time::Duration;

use gpui_apple::metal_renderer::{Blur, set_surface_blur};
use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::{App, Bounds, Pixels, Window};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

use crate::settings;

/// How much of the blur is left `since` coming into focus began, over `length`: all of it at
/// first, none once `length` has gone, easing out (a cubic), so what's shown comes through fast
/// and settles.
pub fn left_after(since: Duration, length: Duration) -> f32 {
    if since >= length {
        return 0.;
    }
    1. - ease_out_cubic(since.as_secs_f32() / length.as_secs_f32())
}

/// Paints over `bounds` what the frame holds under them, blurred by `left` of the settings'
/// `focus_blur_pt`, its corners `corner` points round, through `buffer`, marked anew with it.
pub fn paint(
    bounds: Bounds<Pixels>,
    buffer: &CFRetained<CVPixelBuffer>,
    left: f32,
    corner: f32,
    window: &mut Window,
    cx: &App,
) {
    let scale = window.scale_factor();
    set_surface_blur(buffer, Blur {
        radius: settings::get(cx).focus_blur_pt * left * scale,
        corner: corner * scale,
    });
    window.paint_surface(bounds, buffer.clone());
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::left_after;

    /// It starts all blurred, gives most of the blur up early and settles, and is sharp at its
    /// end and after; a longer one eases the same way, and one of no length is sharp at once.
    #[test]
    fn coming_into_focus_eases_out_and_is_sharp_at_its_end() {
        let length = Duration::from_millis(180);
        assert!((left_after(Duration::ZERO, length) - 1.).abs() < f32::EPSILON);
        let half = left_after(length / 2, length);
        assert!(half < 0.2, "most of it gone halfway: {half}");
        assert!(left_after(length, length) <= 0.);
        assert!(left_after(length * 2, length) <= 0.);
        let longer = left_after(Duration::from_millis(200), Duration::from_millis(400));
        assert!((longer - half).abs() < 1e-6, "{longer} where {half}");
        assert!(left_after(Duration::ZERO, Duration::ZERO) <= 0.);
    }
}
