//! How what the window shows anew comes into focus (`docs/layout.md`, Coming into focus;
//! `docs/native-pages.md` 5): how long a tab shown in another's place, or a page coming back,
//! takes, and how blurred the tab is at first, or that it's sharp at once; and how strongly the
//! panes of a split the person isn't in are faded.

use std::time::Duration;

use super::Settings;

impl Settings {
    /// The fade slider's stops, a share of the theme's own fade (`Palette::away`), from the
    /// faintest to the strongest.
    pub const FADE_STOPS: [f32; 8] = [0.25, 0.5, 0.75, 1., 1.5, 2., 2.5, 3.];

    /// How long a tab shown in another's place, or a page coming back, takes to come into
    /// focus: no time with the blur turned off, so it's sharp at once.
    pub fn focus_fade(&self) -> Duration {
        let length = if self.blur_transitions { self.focus_fade_ms } else { 0 };
        Duration::from_millis(length)
    }

    /// How strongly the panes of a split the person isn't in are faded, a share of the
    /// theme's own fade, within the slider's stops.
    pub fn fade_strength(&self) -> f32 {
        let [faintest, .., strongest] = Self::FADE_STOPS;
        self.fade_strength.clamp(faintest, strongest)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Settings;

    #[test]
    fn coming_into_focus_takes_300_ms_from_8_pt_until_a_person_sets_others_which_are_kept() {
        let default = Settings::default();
        assert_eq!(default.focus_fade(), Duration::from_millis(300));
        assert!((default.focus_blur_pt - 8.).abs() < f32::EPSILON);
        let missing: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(
            (missing.focus_fade(), missing.focus_blur_pt),
            (default.focus_fade(), default.focus_blur_pt),
            "a file from before takes as long as a page coming back did"
        );
        let slower = Settings {
            focus_fade_ms: 400,
            focus_blur_pt: 40.,
            ..Settings::default()
        };
        let json = serde_json::to_value(&slower).unwrap();
        assert_eq!(json["focus_fade_ms"], 400);
        assert_eq!(json["focus_blur_pt"], 40.);
        let back = serde_json::from_value::<Settings>(json).unwrap();
        assert_eq!(back, slower);
        assert_eq!(
            (back.focus_fade(), back.focus_blur_pt),
            (Duration::from_millis(400), 40.)
        );
    }

    #[test]
    fn with_the_blur_off_what_the_window_shows_anew_is_sharp_at_once() {
        let off = Settings {
            blur_transitions: false,
            ..Settings::default()
        };
        assert_eq!(off.focus_fade(), Duration::ZERO);
    }
}
