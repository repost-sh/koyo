//! Appearance › Transitions, in debug builds alone: how long a page coming back takes to fade in
//! (`docs/native-pages.md` 5), with its value beside its slider, for the owner to tune before the
//! default is picked.

use gpui_kit::{App, ParentElement as _, Styled as _, div, px};

use super::components::{SettingRow, SettingsSection, slider};
use super::native_slider::NativeSlider;
use crate::settings;
use crate::theme::{self, Palette};

/// How long fading in can take, in milliseconds, from the quickest: the default, 300, among them.
const LENGTHS: [f32; 8] = [120., 180., 240., 300., 400., 500., 700., 1000.];

/// How wide a value beside its slider is: room for the longest, so the slider stays put as it
/// changes.
const VALUE_WIDTH: f32 = 60.;

pub fn section(cx: &App) -> SettingsSection {
    let p = theme::palette(cx);
    let current = settings::get(cx);
    let length = slider(
        (
            "Page fade",
            "How long a page coming back takes to fade in. Shown in debug builds only.",
        ),
        NativeSlider::new(
            "focus-fade",
            &LENGTHS,
            |settings| settings.focus_fade_ms as f32,
            |settings, length| settings.focus_fade_ms = length as u64,
        ),
        ("Quick", "Slow"),
    );
    SettingsSection::new("Transitions").row(with_value(
        length,
        format!("{} ms", current.focus_fade_ms),
        p,
    ))
}

/// `row`, its slider's value said beside it, in a room of its own.
fn with_value(row: SettingRow, value: String, p: Palette) -> SettingRow {
    let said = div().w(px(VALUE_WIDTH)).flex_shrink_0().text_sm().text_color(p.muted);
    row.control(said.child(value))
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::LENGTHS;
    use crate::settings::Settings;
    use crate::settings_view::appearance::sections;
    use crate::settings_view::ticked_slider::nearest;

    /// Appearance shows the transitions in debug builds, the slider at its default's own stop.
    #[gpui_kit::test]
    fn appearance_has_the_transitions_to_tune_their_defaults_on_stops(cx: &mut TestAppContext) {
        cx.update(crate::test_support::init);
        let shown = cx.read(|cx| {
            (sections(cx).iter()).filter(|section| {
                ["transitions", "page fade"].iter().all(|word| section.matches(word))
            })
            .count()
        });
        assert_eq!(shown, 1);
        let default = Settings::default();
        let on_stop = |stops: &[f32], value: f32| (stops[nearest(stops, value)] - value).abs() < 1e-6;
        assert!(on_stop(&LENGTHS, default.focus_fade_ms as f32));
    }
}
