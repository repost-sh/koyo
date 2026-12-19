//! The theme the Mac's app of the phone's tests draws in as it starts (`mac.rs`): a theme of its
//! own for each appearance, none of Koyo's, so a phone drawing in it is seen to take the Mac's.

use koyo_app_api::Look;
use koyo_term_control::Colors;

/// The look the Mac says: a theme of its own for each appearance, none of Koyo's.
pub const LOOK: Look = Look {
    dark: colors([0x1c, 0x1a, 0x2b], [0xff; 3], [0xb4, 0xbe, 0xfe]),
    light: colors([0xf6, 0xf2, 0xff], [0x1a; 3], [0x72, 0x87, 0xfd]),
};

/// A theme on `ground` in `text`, its cursor the text and every other colour `accent`.
const fn colors(ground: [u8; 3], text: [u8; 3], accent: [u8; 3]) -> Colors {
    Colors {
        background: ground,
        foreground: text,
        cursor: text,
        cursor_text: ground,
        selection_background: accent,
        selection_foreground: ground,
        accent,
        palette: [accent; 16],
    }
}
