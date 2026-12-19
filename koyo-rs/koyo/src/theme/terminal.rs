//! How terminals look in the theme: the panes' and any other view of a terminal's. Their colours
//! are the colour theme's (`koyo_themes`), the same a phone draws them in, for whichever
//! appearance it shows ([`look`] for the panes, [`colors`] for a daemon and a phone).

use gpui_kit::{App, px};
use koyo_term::Look;
use koyo_term_control::Colors;

use crate::settings::Settings;

/// How terminals look in the theme on screen.
pub fn look(cx: &App) -> Look {
    Look {
        font: gpui_kit::font(super::fonts::code(cx)),
        font_size: px(13.),
        line_height: koyo_term_look::LINE_HEIGHT,
        padding: px(8.),
        colors: super::current(cx).colors,
    }
}

/// The colours a terminal is drawn in in the dark appearance when `dark`, else the light, as
/// `settings` pick its theme.
pub fn colors(dark: bool, settings: &Settings) -> Colors {
    settings.themes.theme(dark).colors
}
