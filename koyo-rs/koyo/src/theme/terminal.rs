//! How terminals look in the theme: the panes' and any other view of a terminal's.

use gpui_kit::{Hsla, Rgba, px};
use koyo_term::Look;

use super::Palette;

/// How terminals look in the theme `p`.
pub fn look(p: Palette) -> Look {
    Look {
        font: gpui_kit::font(p.mono),
        font_size: px(13.),
        line_height: 1.2,
        padding: px(8.),
        foreground: rgb(p.text),
        background: rgb(p.card),
        cursor: p.text,
        selection: p.accent.opacity(0.3),
    }
}

fn rgb(colour: Hsla) -> koyo_term_engine::Rgb {
    let Rgba { r, g, b, .. } = colour.into();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    koyo_term_engine::Rgb {
        r: byte(r),
        g: byte(g),
        b: byte(b),
    }
}
