//! A Claude account of the pool's made into the panel's row: its last reading's windows as bars,
//! the week first, then the five hours, then the per-model bucket, with claude-swap's pace marker
//! on the weekly ones.

use koyo_accounts::pace;
use koyo_accounts::pool::{Email, PoolUsage, SetupToken, Window};

use super::model::{Bar, FIVE_HOURS, MODEL_WEEKLY, Provider, Row, WEEKLY};

/// `window`'s bar, `label`led, of a reading heard at `measured_at`: a week's with its pace
/// marker, or the five hours', which reset too fast for one. Neither rolls on past its reset: a
/// Claude window starts again at the next message.
fn bar(label: &str, window: Window, measured_at: f64, weekly: bool) -> Bar {
    let pace = weekly.then(|| pace::compute_pace(window, measured_at));
    Bar {
        label: label.to_owned().into(),
        percent: Some(window.utilization * 100.),
        resets_at: Some(window.resets_at),
        pace: pace.flatten().map(|pace| pace.expected_pct),
        rolls_every: None,
    }
}

/// The 7 days' bar, the 5 hours' when the reading has them, then the per-model bucket's.
pub fn bars(usage: &PoolUsage) -> Vec<Bar> {
    let windows = [
        (WEEKLY, usage.seven_day, true),
        (FIVE_HOURS, usage.five_hour, false),
        (MODEL_WEEKLY, usage.seven_day_overage_included, true),
    ];
    (windows.into_iter())
        .filter_map(|(label, window, weekly)| Some(bar(label, window?, usage.measured_at, weekly)))
        .collect()
}

/// The pool's account `email`, given `token`, as the panel's row, with its last reading, `usage`.
pub fn row(email: &Email, token: &SetupToken, usage: Option<&PoolUsage>, in_use: bool) -> Row {
    Row {
        number: email.to_string(),
        provider: Provider::Anthropic,
        email: email.to_string().into(),
        plan: None,
        in_use,
        bars: usage.map_or_else(Vec::new, bars),
        measured_at: usage.map(|usage| usage.measured_at),
        key: Some(email.clone()),
        expires_at: Some(token.expires_at()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_week_comes_first_then_the_five_hours_when_reported_then_the_models_week() {
        let week = |used: f64| Window {
            utilization: used,
            resets_at: 1_800_100_000.,
        };
        let reading = PoolUsage {
            measured_at: 1_800_000_000.,
            five_hour: Some(Window {
                utilization: 0.12,
                resets_at: 1_800_010_000.,
            }),
            seven_day: Some(week(0.415)),
            seven_day_overage_included: Some(week(0.7)),
        };
        let bars = bars(&reading);
        let labels: Vec<&str> = bars.iter().map(|bar| bar.label.as_ref()).collect();
        assert_eq!(labels, ["7 days", "5 hours", "Fable"]);
        let percents: Vec<String> = bars.iter().map(super::super::words::percent).collect();
        assert_eq!(percents, ["42%", "12%", "70%"]);
        assert_eq!(bars[1].pace, None, "no pace on five hours");
        assert_eq!(bars[2].resets_at, Some(1_800_100_000.));
        let week_alone = PoolUsage {
            five_hour: None,
            seven_day_overage_included: None,
            ..reading
        };
        assert_eq!(super::bars(&week_alone).len(), 1, "a missing five hours is no bar");
    }
}
