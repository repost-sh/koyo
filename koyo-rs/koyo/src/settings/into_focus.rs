//! How what the window shows anew comes into focus (`docs/layout.md`, Coming into focus;
//! `docs/native-pages.md` 5): how long a tab shown in another's place, or a page coming back,
//! takes, and how blurred the tab is at first.

use std::time::Duration;

use super::Settings;

impl Settings {
    /// How long a tab shown in another's place, or a page coming back, takes to come into
    /// focus.
    pub fn focus_fade(&self) -> Duration {
        Duration::from_millis(self.focus_fade_ms)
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
}
