//! What floats over the app's own content, the composer, a chat's floating prompt and pills, the
//! suggestions, a subagent's bar and the rest: a frosted card, as see-through as the card's own
//! colour is, showing what's drawn under it blurred, as frosted glass does (`docs/chat.md`,
//! Floating cards). The blur is the renderer's: a pixel buffer marked to blur
//! (`gpui_apple::metal_renderer::set_surface_blur`), painted under the card's tint, has what
//! the frame holds under it by then drawn there blurred. What floats over a browser page is
//! solid instead (`theme::card::floating`): the renderer can't see under it.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui_apple::metal_renderer::{Blur, set_surface_blur};
use gpui_kit::{Corners, Hsla, IntoElement, ParentElement, Pixels, Styled, canvas, fill, px};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

use super::Palette;
use super::card::{HAIRLINE, hairlined};
use crate::surfaces::marker;

/// How far what's under a frosted card is blurred, in points: the standard deviation of the
/// Gaussian each colour is spread by, as CSS's `blur()` gives it.
const BLUR: f32 = 20.;

/// A radius past half of any card's shorter side: a card rounded by it is round at its ends.
pub const ROUND: Pixels = px(999.);

/// What floats over the app's own content: a card rounded `radius` round, as see-through as the
/// card's own colour is, showing what's under it blurred ([`fill_under`]), as frosted glass
/// does, a hairline round it and a shadow under it. Its first child is the fill, so it's
/// called before anything is put in it.
pub fn card<E: Styled + ParentElement>(surface: E, radius: Pixels, p: Palette) -> E {
    hairlined(surface.rounded(radius), p)
        .shadow_md()
        .child(fill_under(radius, p.card))
}

/// What fills a frosted card rounded `radius` round, under all it holds and its hairline:
/// what's drawn under the card blurred, then `fill_in` over that. Laid out inside the hairline,
/// it's drawn out to the card's edge.
fn fill_under(radius: Pixels, fill_in: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |inside, (), window, _| {
            let bounds = inside.dilate(px(HAIRLINE));
            if let Some(blur) = blur(radius, window.scale_factor()) {
                window.paint_surface(bounds, blur);
            }
            let corners = Corners::all(radius).clamp_radii_for_quad_size(bounds.size);
            window.paint_quad(fill(bounds, fill_in).corner_radii(corners));
        },
    )
    .absolute()
    .inset_0()
}

thread_local! {
    /// The buffers that stand for a blur (`set_surface_blur`), one for each a card's asked for:
    /// how far it blurs and how round its corners are, both in a window's pixels.
    static BLURS: RefCell<HashMap<(u32, u32), CFRetained<CVPixelBuffer>>> = RefCell::default();
}

/// The buffer that stands for the blur of a card rounded `radius` round in a window of `scale`
/// pixels a point; none where there can't be one.
fn blur(radius: Pixels, scale: f32) -> Option<CFRetained<CVPixelBuffer>> {
    let blur = Blur {
        radius: BLUR * scale,
        corner: f32::from(radius) * scale,
    };
    let key = (blur.radius.to_bits(), blur.corner.to_bits());
    BLURS.with_borrow_mut(|kept| {
        if let Some(buffer) = kept.get(&key) {
            return Some(buffer.clone());
        }
        let buffer = marker()?;
        set_surface_blur(&buffer, blur);
        kept.insert(key, buffer.clone());
        Some(buffer)
    })
}

#[cfg(test)]
mod tests;
