//! The colour themes the window is drawn in: one for the dark appearance and one for the light,
//! each kept by its id (`koyo_themes::Theme::id`).

use gpui_kit::Action;
use gpui_kit::component::native_menu::NativeMenu;
use koyo_themes::Theme;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Themes {
    /// The id of the theme for the dark appearance.
    pub dark: String,
    /// The id of the theme for the light appearance.
    pub light: String,
}

/// Koyo starts on its own themes (`Theme::default_for`).
impl Default for Themes {
    fn default() -> Self {
        Themes {
            dark: Theme::default_for(true).id.to_owned(),
            light: Theme::default_for(false).id.to_owned(),
        }
    }
}

impl Themes {
    /// The theme of the dark appearance when `dark`, else of the light: the one its id names, or
    /// Koyo's own for that appearance while it names none of that appearance's, as a file edited
    /// by hand may.
    pub fn theme(&self, dark: bool) -> &'static Theme {
        let id = if dark { &self.dark } else { &self.light };
        Theme::find(id)
            .filter(|theme| theme.dark == dark)
            .unwrap_or_else(|| Theme::default_for(dark))
    }

    /// Picks `theme` for its own appearance.
    pub fn pick(&mut self, theme: &Theme) {
        let id = theme.id.to_owned();
        if theme.dark {
            self.dark = id;
        } else {
            self.light = id;
        }
    }
}

/// Picks a theme for its appearance, from the Appearance settings' menus.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct PickTheme(pub &'static Theme);

/// The themes for the dark appearance when `dark`, else for the light, with `picked` checked: a
/// family's variants in a submenu of the family's, a family of one by its name.
pub fn theme_menu(dark: bool, picked: &Theme) -> NativeMenu {
    let mut menu = NativeMenu::new();
    let mut themes = Theme::all(dark).peekable();
    while let Some(first) = themes.next() {
        let mut family = vec![first];
        while let Some(next) = themes.next_if(|next| next.family == first.family) {
            family.push(next);
        }
        let item = |theme: &'static Theme, label: &'static str, menu: NativeMenu| {
            menu.menu_with_check(label, theme == picked, Box::new(PickTheme(theme)))
        };
        menu = match family.as_slice() {
            [only] => item(only, only.name, menu),
            variants => {
                let submenu = (variants.iter())
                    .fold(NativeMenu::new(), |submenu, variant| {
                        item(variant, variant.variant, submenu)
                    });
                menu.submenu(first.family, submenu)
            }
        };
    }
    menu
}
