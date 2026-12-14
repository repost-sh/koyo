//! How terminals look in the theme: the panes' and any other view of a terminal's. Their default
//! colours are every device's (`koyo_term_look`), the dark ground tinted as the card is in the
//! gradient theme's hue.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Hsla, Rgba, px};
use koyo_term::Look;

/// How terminals look in the theme on screen.
pub fn look(cx: &App) -> Look {
    let p = super::palette(cx);
    let base = if cx.theme().mode.is_dark() {
        koyo_term_look::DARK
    } else {
        koyo_term_look::LIGHT
    };
    Look {
        font: gpui_kit::font(p.mono),
        font_size: px(13.),
        line_height: koyo_term_look::LINE_HEIGHT,
        padding: px(8.),
        foreground: base.foreground.into(),
        background: rgb(super::card_tinted(hsla(base.background), cx)),
        cursor: p.text,
        selection: p.accent.opacity(0.3),
    }
}

fn hsla([r, g, b]: [u8; 3]) -> Hsla {
    let channel = |v: u8| f32::from(v) / 255.;
    Rgba {
        r: channel(r),
        g: channel(g),
        b: channel(b),
        a: 1.,
    }
    .into()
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
