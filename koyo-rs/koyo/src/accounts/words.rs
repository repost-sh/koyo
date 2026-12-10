//! What the panel and Settings say of an account, worked out as it's drawn: the percent ("?" for
//! an unknown, never 0 %; the limit is the bar's red), a reading's age, and the day a token runs
//! out.

use koyo_accounts::oauth::login_expiry_clock;

use super::model::{Bar, Provider, Row};

/// "72%", or "?" for an unknown: never 0 %.
pub fn percent(bar: &Bar) -> String {
    bar.percent
        .map_or_else(|| "?".to_owned(), |percent| format!("{percent:.0}%"))
}

/// An account's last line: when the window resets and how old the reading is.
pub fn status(row: &Row, now: f64) -> String {
    let Some(measured) = row.measured_at else {
        return match row.provider {
            Provider::Anthropic => "Not read yet".to_owned(),
            Provider::Google if row.in_use => "Not read yet".to_owned(),
            Provider::Google => "Click to switch".to_owned(),
        };
    };
    let read = age(measured, now);
    let next_reset = row
        .primary_bar()
        .and_then(|bar| bar.as_of(now).resets_at);
    match next_reset {
        Some(at) => format!("Resets {} · read {read}", login_expiry_clock(at, now)),
        None => format!("Read {read}"),
    }
}

/// How long ago `at` was.
pub fn age(at: f64, now: f64) -> String {
    crate::ago::ago((now - at).max(0.) as u64)
}

/// The day of `at`, seconds since the epoch, here: "7 Dec 2027".
pub fn day(at: f64) -> String {
    chrono::DateTime::from_timestamp(at as i64, 0).map_or_else(String::new, |at| {
        at.with_timezone(&chrono::Local).format("%-d %b %Y").to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(percent: Option<f64>, resets_at: Option<f64>) -> Bar {
        Bar {
            label: "7 days".into(),
            percent,
            resets_at,
            pace: Some(50.),
            period_s: koyo_accounts::pace::WEEKLY_PERIOD_S,
        }
    }

    #[test]
    fn an_unknown_is_a_question_mark_never_zero() {
        assert_eq!(percent(&bar(None, None)), "?");
        assert_eq!(percent(&bar(Some(0.), None)), "0%");
        assert_eq!(percent(&bar(Some(72.4), None)), "72%");
    }

    #[test]
    fn a_weekly_window_past_its_reset_is_empty_and_rolls_on_by_whole_weeks() {
        use koyo_accounts::pace::WEEKLY_PERIOD_S;
        let now = 1_800_000_000.;
        let before = bar(Some(83.), Some(now + 60.));
        assert_eq!(before.as_of(now), before);
        assert_eq!(before.used(now), Some(83.));
        let passed = bar(Some(83.), Some(now - 10.)).as_of(now);
        assert_eq!(passed.percent, Some(0.));
        assert_eq!(passed.resets_at, Some(now - 10. + WEEKLY_PERIOD_S));
        assert_eq!(passed.pace, None);
        assert_eq!(bar(Some(83.), Some(now - 10.)).used(now), Some(0.));
        let long_ago = bar(Some(83.), Some(now - 2. * WEEKLY_PERIOD_S - 10.)).as_of(now);
        assert_eq!(long_ago.resets_at, Some(now - 10. + WEEKLY_PERIOD_S));
    }
}
