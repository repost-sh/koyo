//! Koyo's colour themes, the same on every device: each variant terminalcolors.com tags dark or
//! light, as `script/themes` fetched it into `themes.txt`, which the build turns into [`ALL`].
//! A theme is a terminal's colours, its sixteen ANSI colours among them, and an accent; the
//! colours the interface is drawn in come from those ([`Ui`]), so the Mac's window, its
//! terminals and the phone's screens all draw one theme.

use serde::{Deserialize, Serialize};

mod ui;

#[cfg(test)]
mod tests;

pub use ui::{Code, Shade, Ui};

/// Red, green and blue.
pub type Rgb = [u8; 3];

/// A theme's colours: what a terminal draws where its program sets none, and its accent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Colors {
    /// The ground cells with no colour of their own are drawn on.
    pub background: Rgb,
    /// The text drawn with no colour of its own.
    pub foreground: Rgb,
    pub cursor: Rgb,
    /// The text under a block cursor.
    pub cursor_text: Rgb,
    /// The ground of selected text, and the text on it.
    pub selection_background: Rgb,
    pub selection_foreground: Rgb,
    /// What the theme sets apart in: links, switches, what's chosen.
    pub accent: Rgb,
    /// The sixteen colours a program names by number: black, red, green, yellow, blue, magenta,
    /// cyan and white, then their bright forms.
    pub palette: [Rgb; 16],
}

/// A theme the person can pick.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Theme {
    /// What the settings keep it by: `<family>-<variant>`, as the site names its download.
    pub id: &'static str,
    /// What the person reads: the family, and the variant unless it's the family's one.
    pub name: &'static str,
    /// The family it's a variant of, as a menu groups the family's variants under it, and the
    /// variant's own name among them ("Default" for a family's one).
    pub family: &'static str,
    pub variant: &'static str,
    /// The key of the credit it comes from (`CREDITS`).
    pub credit: &'static str,
    /// Whether it's a dark theme, picked for the dark appearance, or a light one.
    pub dark: bool,
    pub colors: Colors,
}

/// Whose work some of the themes are: a source they come from, its repository and its licence.
#[derive(Debug, PartialEq, Eq)]
pub struct Credit {
    /// What a theme names it by (`Theme::credit`).
    pub key: &'static str,
    /// The theme's or its family's name, as its authors give it.
    pub name: &'static str,
    /// Where it's kept.
    pub repo: &'static str,
    /// Its licence, as an SPDX id.
    pub licence: &'static str,
    /// What else there is to say of where its colours come from, empty when nothing.
    pub note: &'static str,
    /// The licence's text, as its source gives it.
    pub text: &'static str,
}

impl Credit {
    /// The themes that come from it, in the catalogue's order.
    pub fn themes(&self) -> impl Iterator<Item = &'static Theme> + use<'_> {
        ALL.iter().filter(move |theme| theme.credit == self.key)
    }
}

include!(concat!(env!("OUT_DIR"), "/themes.rs"));

impl Theme {
    /// The theme `id` names, if one does.
    pub fn find(id: &str) -> Option<&'static Theme> {
        ALL.iter().find(|theme| theme.id == id)
    }

    /// The themes for the dark appearance when `dark`, else for the light, in the site's order.
    pub fn all(dark: bool) -> impl Iterator<Item = &'static Theme> {
        ALL.iter().filter(move |theme| theme.dark == dark)
    }

    /// The theme Koyo starts on in the dark appearance when `dark`, GitHub Dark, else in the
    /// light, Kanso Pearl.
    pub fn default_for(dark: bool) -> &'static Theme {
        if dark { DEFAULT_DARK } else { DEFAULT_LIGHT }
    }

    /// The colours the interface is drawn in under this theme.
    pub fn ui(&self) -> Ui {
        Ui::of(&self.colors, self.dark)
    }
}
