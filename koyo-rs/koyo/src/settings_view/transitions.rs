//! Appearance › Transitions, in debug builds alone: how long a tab shown in another's place, or a
//! page coming back, takes to come into focus, and how blurred the tab is at first
//! (`docs/layout.md`, Coming into focus), each with its value beside its slider, for the owner
//! to tune before the defaults are picked.

use gpui_kit::{App, ParentElement as _, Styled as _, div, px};

use super::components::{SettingRow, SettingsSection, slider};
use super::native_slider::NativeSlider;
use crate::settings;
use crate::theme::{self, Palette};

/// How long coming into focus can take, in milliseconds, from the quickest: the default, 300,
/// among them.
const LENGTHS: [f32; 8] = [120., 180., 240., 300., 400., 500., 700., 1000.];

/// How blurred a tab can be at first, in points, from the least: the default, 8, among them.
const BLURS: [f32; 8] = [4., 8., 12., 16., 20., 28., 40., 56.];

/// How wide a value beside its slider is: room for the longest, so the slider stays put as it
/// changes.
const VALUE_WIDTH: f32 = 60.;

pub fn section(cx: &App) -> SettingsSection {
    let p = theme::palette(cx);
    let current = settings::get(cx);
    let length = slider(
        (
            "Coming into focus",
            "How long a tab shown in another's place, or a page coming back, takes to come into \
             focus from blurred. Shown in debug builds only.",
        ),
        NativeSlider::new(
            "focus-fade",
            &LENGTHS,
            |settings| settings.focus_fade_ms as f32,
            |settings, length| settings.focus_fade_ms = length as u64,
        ),
        ("Quick", "Slow"),
    );
    let blur = slider(
        (
            "Blur",
            "How blurred a tab shown in another's place is as it starts coming into focus. Shown \
             in debug builds only.",
        ),
        NativeSlider::new(
            "focus-blur",
            &BLURS,
            |settings| settings.focus_blur_pt,
            |settings, blur| settings.focus_blur_pt = blur,
        ),
        ("Less", "More"),
    );
    SettingsSection::new("Transitions")
        .row(with_value(length, format!("{} ms", current.focus_fade_ms), p))
        .row(with_value(blur, format!("{} pt", current.focus_blur_pt), p))
}

/// `row`, its slider's value said beside it, in a room of its own.
fn with_value(row: SettingRow, value: String, p: Palette) -> SettingRow {
    let said = div().w(px(VALUE_WIDTH)).flex_shrink_0().text_sm().text_color(p.muted);
    row.control(said.child(value))
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::{BLURS, LENGTHS};
    use crate::settings::Settings;
    use crate::settings_view::appearance::sections;
    use crate::settings_view::ticked_slider::nearest;

    /// Appearance shows the transitions in debug builds, each slider at its default's own stop.
    #[gpui_kit::test]
    fn appearance_has_the_transitions_to_tune_their_defaults_on_stops(cx: &mut TestAppContext) {
        cx.update(crate::test_support::init);
        let shown = cx.read(|cx| {
            (sections(cx).iter()).filter(|section| {
                ["transitions", "coming into focus", "blur"].iter().all(|word| section.matches(word))
            })
            .count()
        });
        assert_eq!(shown, 1);
        let default = Settings::default();
        let on_stop = |stops: &[f32], value: f32| (stops[nearest(stops, value)] - value).abs() < 1e-6;
        assert!(on_stop(&LENGTHS, default.focus_fade_ms as f32));
        assert!(on_stop(&BLURS, default.focus_blur_pt));
    }
}
