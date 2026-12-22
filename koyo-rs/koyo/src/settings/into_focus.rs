//! How a page coming back fades in (`docs/native-pages.md` 5): how long it takes; and how
//! strongly the panes of a split the person isn't in are faded.

use std::time::Duration;

use super::Settings;

impl Settings {
    /// The fade slider's stops, a share of the theme's own fade (`Palette::away`), from the
    /// faintest to the strongest.
    pub const FADE_STOPS: [f32; 8] = [0.25, 0.5, 0.75, 1., 1.5, 2., 2.5, 3.];

    /// How long a page coming back takes to fade in over the picture it last showed.
    pub fn focus_fade(&self) -> Duration {
        Duration::from_millis(self.focus_fade_ms)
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
    fn a_page_coming_back_fades_in_over_300_ms_until_a_person_sets_another_which_is_kept() {
        let default = Settings::default();
        assert_eq!(default.focus_fade(), Duration::from_millis(300));
        let missing: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(
            missing.focus_fade(),
            default.focus_fade(),
            "a file from before takes as long"
        );
        let slower = Settings {
            focus_fade_ms: 400,
            ..Settings::default()
        };
        let json = serde_json::to_value(&slower).unwrap();
        assert_eq!(json["focus_fade_ms"], 400);
        let back = serde_json::from_value::<Settings>(json).unwrap();
        assert_eq!(back, slower);
        assert_eq!(back.focus_fade(), Duration::from_millis(400));
    }
}
