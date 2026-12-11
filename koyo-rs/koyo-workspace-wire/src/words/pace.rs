//! How a step under way goes, as a worktree's row and the Environment panel say it beside the
//! step (`docs/cloud.md` 6.1, 6.3): how long it's been under way, as a chat says how long it's
//! worked, "1m 42s"; and, once the last times say, how long what's left of it and the steps after
//! it should take, "about 4 min left".

use koyo_agent_wire::words::duration;

use crate::pace::{Count, Pace};

impl Pace {
    /// How the step goes at `now`, in seconds since 1970: "1m 42s · about 4 min left", or how
    /// long it's been under way alone while the last times don't say what's left; nothing in its
    /// first second.
    pub fn sentence(&self, now: u64) -> Option<String> {
        let under_way = now.saturating_sub(self.since);
        if under_way == 0 {
            return None;
        }
        let took = duration(under_way);
        Some(match self.left(now) {
            Some(left) => format!("{took} · {}", left_words(left)),
            None => took,
        })
    }

    /// How long what's left of the step and the steps after it should take at `now`, in
    /// seconds, as the last times say: none while they don't, or once the step has taken longer
    /// than they say and none comes after it.
    pub fn left(&self, now: u64) -> Option<u64> {
        let under_way = now.saturating_sub(self.since);
        let left = self.takes?.saturating_sub(under_way) + self.after?;
        (left > 0).then_some(left)
    }
}

impl Count {
    /// How much of the whole is done, from 0 to 1.
    pub fn share(self) -> f32 {
        let thousandths = (self.done.min(self.of) * 1000).checked_div(self.of).unwrap_or(0);
        f32::from(u16::try_from(thousandths).unwrap_or(1000)) / 1000.
    }
}

/// `seconds` left, as said: "under a minute left", "about 4 min left", "about 1 h 5 min left".
fn left_words(seconds: u64) -> String {
    let minutes = (seconds + 30) / 60;
    match minutes {
        0 => "under a minute left".to_owned(),
        1..60 => format!("about {minutes} min left"),
        _ => format!("about {} h {} min left", minutes / 60, minutes % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pace(takes: Option<u64>, after: Option<u64>) -> Pace {
        Pace {
            since: 1_000,
            count: None,
            takes,
            after,
        }
    }

    #[test]
    fn a_step_says_how_long_it_s_been_under_way_and_what_s_left_once_the_last_times_say() {
        let unknown = pace(None, None);
        assert_eq!(unknown.sentence(1_000), None, "its first second");
        assert_eq!(unknown.sentence(1_102).as_deref(), Some("1m 42s"));
        let known = pace(Some(180), Some(150));
        assert_eq!(known.sentence(1_102).as_deref(), Some("1m 42s · about 4 min left"));
        assert_eq!(known.left(1_102), Some(228));
        let longer = pace(Some(60), Some(20));
        assert_eq!(longer.sentence(1_102).as_deref(), Some("1m 42s · under a minute left"));
        assert_eq!(pace(Some(60), Some(0)).sentence(1_102).as_deref(), Some("1m 42s"));
        assert_eq!(pace(Some(180), None).sentence(1_102).as_deref(), Some("1m 42s"));
        let long = pace(Some(4_000), Some(0));
        assert_eq!(long.sentence(1_010).as_deref(), Some("10s · about 1 h 7 min left"));
    }

    #[test]
    fn a_count_is_its_share_of_the_whole() {
        let share = |done, of| Count { done, of }.share();
        assert!((share(1, 4) - 0.25).abs() < f32::EPSILON);
        assert!((share(4, 4) - 1.).abs() < f32::EPSILON);
        assert!((share(5, 4) - 1.).abs() < f32::EPSILON, "never past the whole");
        assert!(share(0, 0).abs() < f32::EPSILON);
    }
}
