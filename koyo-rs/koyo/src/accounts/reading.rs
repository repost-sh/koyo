//! A Claude account of the pool's made into the panel's row: its reading (claude-swap's
//! `build_usage_result` shape, `seven_day`, `five_hour` and `scoped` windows, each
//! `{pct, resets_at}`) as bars, with claude-swap's pace marker on the weekly ones; and a chat's
//! limits as the accounts crate takes them.

use koyo_accounts::oauth::{LiveLimits, LiveWindow, parse_reset_ts};
use koyo_accounts::pace;
use koyo_accounts::pool::{Email, PoolUsage, SetupToken};
use koyo_agent::protocol::limits::{AccountLimits, LimitWindow};
use serde_json::Value;

use super::model::{Bar, FIVE_HOURS, FIVE_HOURS_S, Provider, Row, WEEKLY};

/// How far a window's use moves, in percent, before a chat's limits are written again while the
/// last write stands.
const MOVED_PCT: f64 = 1.;

/// `window`'s bar, `label`led, of a reading measured at `measured_at`: a week's with its pace
/// marker, or the five hours', which reset too fast for one.
fn bar(label: &str, window: &Value, measured_at: f64, weekly: bool) -> Bar {
    let pace = weekly.then(|| pace::compute_pace(Some(window), Some(measured_at)));
    Bar {
        label: label.to_owned().into(),
        percent: window.get("pct").and_then(Value::as_f64),
        resets_at: parse_reset_ts(window.get("resets_at").and_then(Value::as_str)),
        pace: pace.flatten().map(|pace| pace.expected_pct),
        period_s: if weekly { pace::WEEKLY_PERIOD_S } else { FIVE_HOURS_S },
    }
}

/// The 7 days' bar, the 5 hours' when the reading has it, then each model's, from a reading
/// measured at `measured_at`.
pub fn bars(usage: &Value, measured_at: f64) -> Vec<Bar> {
    let window = |key: &str, label: &str, weekly: bool| {
        (usage.get(key)).map(|window| bar(label, window, measured_at, weekly))
    };
    let weekly = window("seven_day", WEEKLY, true);
    let five_hours = window("five_hour", FIVE_HOURS, false);
    let models = (usage.get("scoped").and_then(Value::as_array))
        .into_iter()
        .flatten()
        .filter_map(|window| {
            let name = window.get("name").and_then(Value::as_str)?;
            Some(bar(name, window, measured_at, true))
        });
    weekly.into_iter().chain(five_hours).chain(models).collect()
}

/// The pool's account `email`, given `token`, as the panel's row, with its last reading, `usage`.
pub fn row(email: &Email, token: &SetupToken, usage: Option<&PoolUsage>, in_use: bool) -> Row {
    Row {
        number: email.to_string(),
        provider: Provider::Anthropic,
        email: email.to_string().into(),
        plan: None,
        in_use,
        bars: usage.map_or_else(Vec::new, |usage| {
            bars(&Value::Object(usage.usage.clone()), usage.measured_at)
        }),
        measured_at: usage.map(|usage| usage.measured_at),
        key: Some(email.clone()),
        expires_at: Some(token.expires_at()),
    }
}

fn live_window(window: &LimitWindow) -> LiveWindow {
    LiveWindow {
        utilization_fraction: window.utilization,
        resets_at: parse_reset_ts(Some(&window.resets_at.0)),
    }
}

/// Whether `newer` limits moved from `written`: a window came or went, its use by a point or
/// more, or its reset.
pub fn moved(written: &LiveLimits, newer: &LiveLimits) -> bool {
    let window = |a: Option<LiveWindow>, b: Option<LiveWindow>| match (a, b) {
        (Some(a), Some(b)) => {
            let used = (a.utilization_fraction - b.utilization_fraction).abs() * 100.;
            let reset = match (a.resets_at, b.resets_at) {
                (Some(a), Some(b)) => (a - b).abs() >= 1.,
                (None, None) => false,
                _ => true,
            };
            used >= MOVED_PCT || reset
        }
        (None, None) => false,
        _ => true,
    };
    window(written.five_hour, newer.five_hour)
        || window(written.seven_day, newer.seven_day)
        || window(
            written.seven_day_overage_included,
            newer.seven_day_overage_included,
        )
}

/// A chat's response's limits as the accounts crate takes them: the five hours, the week and
/// the per-model bucket (Fable's `7d_oi`), each a fraction with its reset.
pub fn live_limits(limits: &AccountLimits) -> LiveLimits {
    LiveLimits {
        five_hour: limits.five_hour.as_ref().map(live_window),
        seven_day: limits.seven_day.as_ref().map(live_window),
        seven_day_overage_included: limits.seven_day_overage_included.as_ref().map(live_window),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_week_comes_first_then_the_five_hours_when_reported_then_each_models_window() {
        let usage = json!({
            "five_hour": {"pct": 12.0, "resets_at": "2027-01-10T08:00:00+00:00"},
            "seven_day": {"pct": 41.5, "resets_at": "2027-01-15T08:00:00+00:00"},
            "scoped": [{"name": "Fable", "pct": 70.0, "resets_at": "2027-01-15T08:00:00Z"}],
        });
        let bars = bars(&usage, 1_800_000_000.);
        let labels: Vec<&str> = bars.iter().map(|bar| bar.label.as_ref()).collect();
        assert_eq!(labels, ["7 days", "5 hours", "Fable"]);
        assert_eq!((bars[0].percent, bars[1].percent), (Some(41.5), Some(12.)));
        assert_eq!(bars[1].pace, None, "no pace on five hours");
        assert_eq!(bars[2].resets_at, bars[0].resets_at);
        let week_alone = super::bars(&json!({"seven_day": {"pct": 3.0}}), 1_800_000_000.);
        assert_eq!(week_alone.len(), 1, "a missing five hours is no bar");
    }

    #[test]
    fn an_unknown_utilization_stays_unknown() {
        let unknown = bars(&json!({"seven_day": {"pct": null}}), 1_800_000_000.);
        assert_eq!(unknown[0].percent, None);
    }

    #[test]
    fn limits_move_by_a_point_a_reset_or_a_window_coming_or_going() {
        let week = |used: f64, resets: f64| LiveWindow {
            utilization_fraction: used,
            resets_at: Some(resets),
        };
        let limits = |seven_day| LiveLimits {
            five_hour: None,
            seven_day,
            seven_day_overage_included: None,
        };
        let written = limits(Some(week(0.40, 1_800_000_000.)));
        assert!(!moved(&written, &limits(Some(week(0.405, 1_800_000_000.)))));
        assert!(moved(&written, &limits(Some(week(0.415, 1_800_000_000.)))));
        assert!(moved(&written, &limits(Some(week(0.40, 1_800_604_800.)))));
        assert!(moved(&written, &limits(None)));
    }
}
