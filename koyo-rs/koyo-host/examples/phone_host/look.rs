//! The themes the Mac's app of the phone's tests draws in (`mac.rs`): as it starts, a theme of
//! its own for each appearance, none of Koyo's, so a phone drawing in it is seen to take the
//! Mac's; then the ones of Koyo's it's told to pick, as `settings_set` picks them.

use koyo_app_api::{ControlError, Look};
use koyo_term_control::Colors;
use koyo_themes::Theme;

/// The Mac's themes: their colours, and the ids of the ones of Koyo's it picked, empty for its
/// own.
pub struct Themes {
    pub look: Look,
    pub dark: String,
    pub light: String,
}

impl Themes {
    /// The Mac's own, as it starts.
    pub const fn new() -> Themes {
        Themes {
            look: LOOK,
            dark: String::new(),
            light: String::new(),
        }
    }

    /// Picks the theme `dark` names for the dark appearance and `light` for the light, each
    /// left as it is where it's none: whether that changed them. One that names no theme of
    /// its appearance changes nothing.
    pub fn pick(&mut self, dark: Option<&str>, light: Option<&str>) -> Result<bool, ControlError> {
        let named = |id: Option<&str>, dark: bool| {
            id.map(|id| {
                Theme::find(id).filter(|theme| theme.dark == dark).ok_or_else(|| {
                    ControlError::invalid_input(format!("no theme {id} for that appearance"))
                })
            })
            .transpose()
        };
        let (dark, light) = (named(dark, true)?, named(light, false)?);
        let before = self.look;
        if let Some(theme) = dark {
            (self.look.dark, self.dark) = (theme.colors, theme.id.to_owned());
        }
        if let Some(theme) = light {
            (self.look.light, self.light) = (theme.colors, theme.id.to_owned());
        }
        Ok(self.look != before)
    }
}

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
