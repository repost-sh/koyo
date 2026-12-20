//! Koyo's colour themes as the phone picks them for a Mac: every one in the phone's own
//! catalogue (`koyo_themes`), and a pick sent to the Mac's app as its settings take it
//! (`settings_set`), which its look and its settings then tell every phone following them.

use std::sync::Arc;

use koyo_app_api::ops::settings::{SettingsSet, SettingsSetInput};
use koyo_pool_api::DeviceId;
use koyo_themes::Theme;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::shared::Shared;

/// A theme a Mac can be set to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeChoice {
    /// What a pick names it by: `<family>-<variant>`.
    pub id: String,
    /// What the person reads, and the family and the variant's own name, as a menu groups them.
    pub name: String,
    pub family: String,
    pub variant: String,
    /// Whether it's for the dark appearance, else the light.
    pub dark: bool,
}

/// The themes the Macs pick from, the dark ones first, in the catalogue's order.
pub fn choices() -> Vec<ThemeChoice> {
    (Theme::all(true).chain(Theme::all(false)))
        .map(|theme| ThemeChoice {
            id: theme.id.to_owned(),
            name: theme.name.to_owned(),
            family: theme.family.to_owned(),
            variant: theme.variant.to_owned(),
            dark: theme.dark,
        })
        .collect()
}

/// Picks the theme `id` names on the Mac `host`, for the appearance it's a theme of.
pub fn pick(shared: &Arc<Shared>, host: DeviceId, id: &str) -> Result<(), PhoneError> {
    let theme = Theme::find(id).ok_or_else(|| PhoneError::Request(format!("no theme {id}")))?;
    let named = Some(theme.id.to_owned());
    let input = if theme.dark {
        SettingsSetInput {
            dark_theme: named,
            ..SettingsSetInput::default()
        }
    } else {
        SettingsSetInput {
            light_theme: named,
            ..SettingsSetInput::default()
        }
    };
    let client = shared.app(host)?;
    shared.on_app(host, client.call::<SettingsSet>(input, None)).map(drop)
}
