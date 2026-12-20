//! Acknowledgements: whose work Koyo's colour themes are (`koyo_themes::CREDITS`), one section for
//! each source, the themes that come from it, where it's kept and its licence, as its source
//! words it.

use gpui_kit::App;

use super::components::{SettingRow, SettingsSection};

pub fn sections(_: &App) -> Vec<SettingsSection> {
    (koyo_themes::CREDITS.iter())
        .map(|credit| {
            let themes: Vec<&str> = credit.themes().map(|theme| theme.name).collect();
            let section = SettingsSection::new(credit.name)
                .row(SettingRow::new("Themes").description(themes.join(", ")));
            let section = if credit.note.is_empty() {
                section
            } else {
                section.row(SettingRow::new("Colours").description(credit.note))
            };
            section
                .row(
                    SettingRow::new(format!("Licence: {}", credit.licence))
                        .description(credit.repo),
                )
                .row(SettingRow::new("Licence text").description(credit.text))
        })
        .collect()
}
