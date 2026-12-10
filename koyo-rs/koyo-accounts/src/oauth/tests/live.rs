//! A chat's reply's windows made a reading (`headers.rs`): each window reported, as a percentage
//! with its reset, Fable's bucket among the models' windows; a window not reported isn't in it,
//! and one that can't be read fails it.

use super::{fixed_now, num};
use crate::oauth::{LiveLimits, LiveWindow};

fn window(fraction: f64, ahead_s: f64) -> LiveWindow {
    LiveWindow {
        utilization_fraction: fraction,
        resets_at: Some(fixed_now() + ahead_s),
    }
}

#[test]
fn each_window_reported_is_in_the_reading_with_its_reset() {
    let limits = LiveLimits {
        five_hour: Some(window(0.4237, 3600.)),
        seven_day: Some(window(0.5, 86_400.)),
        seven_day_overage_included: Some(window(0.61, 86_400.)),
    };
    let reading = serde_json::Value::Object(limits.reading(fixed_now()).unwrap());
    assert_eq!(num(&reading, &["five_hour", "pct"]), Some(42.37));
    assert_eq!(reading["five_hour"]["resets_at"], "2026-03-23T13:00:00+00:00");
    assert_eq!(num(&reading, &["seven_day", "pct"]), Some(50.));
    assert_eq!(reading["scoped"][0]["name"], "Fable");
    assert_eq!(reading["scoped"][0]["pct"], 61.0);
}

#[test]
fn a_week_reported_alone_is_a_reading_of_the_week_alone() {
    let limits = LiveLimits {
        seven_day: Some(window(0.2, 86_400.)),
        ..LiveLimits::default()
    };
    let reading = limits.reading(fixed_now()).unwrap();
    assert!(!reading.contains_key("five_hour"));
    assert_eq!(reading["seven_day"]["pct"], 20.0);
}

#[test]
fn nothing_reported_or_a_window_that_cant_be_read_is_no_reading() {
    assert_eq!(LiveLimits::default().reading(fixed_now()), None);
    let unreadable = LiveLimits {
        five_hour: Some(window(f64::NAN, 3600.)),
        seven_day: Some(window(0.2, 86_400.)),
        seven_day_overage_included: None,
    };
    assert_eq!(unreadable.reading(fixed_now()), None);
}
