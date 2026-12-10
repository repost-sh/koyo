//! From claude-swap's `tests/test_oauth.py` (0fe22a8), `TestFetchUsage`: the usage endpoint's
//! answer normalised, which a chat's reply's windows are read through.

use serde_json::{Value, json};

use super::{fixed_now, num};
use crate::oauth::*;
use crate::testing::iso;

fn fetch_with_response(payload: &Value) -> Option<Value> {
    build_usage_result(payload, fixed_now()).ok().flatten()
}

#[test]
fn success() {
    let future = iso(fixed_now() + 3600.);
    let result = fetch_with_response(&json!({
        "five_hour": {"utilization": 22.0, "resets_at": future},
        "seven_day": {"utilization": 61.0, "resets_at": future},
    }))
    .unwrap();
    assert_eq!(num(&result, &["five_hour", "pct"]), Some(22.));
    assert_eq!(num(&result, &["seven_day", "pct"]), Some(61.));
    assert_eq!(result["five_hour"]["countdown"], "1h 0m");
}

#[test]
fn bad_response() {
    assert_eq!(fetch_with_response(&json!({})), None);
}

#[test]
fn null_resets_at() {
    let future = iso(fixed_now() + 22. * 3600.);
    let result = fetch_with_response(&json!({
        "five_hour": {"utilization": 0.0, "resets_at": null},
        "seven_day": {"utilization": 100.0, "resets_at": future},
    }))
    .unwrap();
    assert_eq!(num(&result, &["five_hour", "pct"]), Some(0.));
    assert!(result["five_hour"].get("clock").is_none());
    assert!(result["five_hour"].get("countdown").is_none());
    assert_eq!(num(&result, &["seven_day", "pct"]), Some(100.));
    assert!(result["seven_day"].get("clock").is_some());
    assert!(result["seven_day"].get("countdown").is_some());
}

fn windows_and(extra: &Value) -> Value {
    let mut payload = json!({
        "five_hour": {"utilization": 22.0, "resets_at": null},
        "seven_day": {"utilization": 61.0, "resets_at": null},
    });
    for (key, value) in extra.as_object().unwrap() {
        payload[key] = value.clone();
    }
    payload
}

#[test]
fn extra_usage_complete() {
    let result = fetch_with_response(&windows_and(&json!({"extra_usage": {
        "is_enabled": true, "used_credits": 72900, "monthly_limit": 500_000,
        "utilization": 14.58, "currency": "USD",
    }})))
    .unwrap();
    assert_eq!(num(&result, &["five_hour", "pct"]), Some(22.));
    assert_eq!(num(&result, &["seven_day", "pct"]), Some(61.));
    assert_eq!(num(&result, &["spend", "used"]), Some(729.));
    assert_eq!(num(&result, &["spend", "limit"]), Some(5000.));
    assert_eq!(num(&result, &["spend", "pct"]), Some(14.58));
    assert_eq!(result["spend"]["currency"], "USD");
}

#[test]
fn extra_usage_unlimited_keeps_other_rows() {
    let result = fetch_with_response(&windows_and(&json!({"extra_usage": {
        "is_enabled": true, "used_credits": 72900, "monthly_limit": null,
        "utilization": null, "currency": "USD",
    }})))
    .unwrap();
    assert_eq!(num(&result, &["five_hour", "pct"]), Some(22.));
    assert_eq!(num(&result, &["seven_day", "pct"]), Some(61.));
    assert!(result.get("spend").is_none());
}

#[test]
fn extra_usage_partial_keeps_other_rows() {
    let result = fetch_with_response(&windows_and(&json!({"extra_usage": {
        "is_enabled": true, "used_credits": null, "monthly_limit": 500_000, "utilization": 14.58,
    }})))
    .unwrap();
    assert_eq!(num(&result, &["five_hour", "pct"]), Some(22.));
    assert!(result.get("spend").is_none());
}

#[test]
fn extra_usage_disabled_keeps_other_rows() {
    let result = fetch_with_response(&windows_and(&json!({"extra_usage": {
        "is_enabled": false, "used_credits": 72900, "monthly_limit": 500_000, "utilization": 14.58,
    }})))
    .unwrap();
    assert_eq!(num(&result, &["seven_day", "pct"]), Some(61.));
    assert!(result.get("spend").is_none());
}

#[test]
fn scoped_per_model_limits() {
    let future = iso(fixed_now() + 3. * 3600.);
    let result = fetch_with_response(&json!({
        "five_hour": {"utilization": 7.0, "resets_at": null},
        "seven_day": {"utilization": 72.0, "resets_at": null},
        "seven_day_opus": null,
        "limits": [
            {"kind": "session", "group": "session", "percent": 7,
             "resets_at": null, "scope": null, "is_active": false},
            {"kind": "weekly_all", "group": "weekly", "percent": 72,
             "resets_at": null, "scope": null, "is_active": false},
            {"kind": "weekly_scoped", "group": "weekly", "percent": 100,
             "severity": "critical", "resets_at": future,
             "scope": {"model": {"id": null, "display_name": "Fable"}, "surface": null},
             "is_active": true},
        ],
    }))
    .unwrap();
    let scoped = result["scoped"].as_array().unwrap();
    assert_eq!(scoped.len(), 1);
    let fable = &scoped[0];
    assert_eq!(fable["name"], "Fable");
    assert_eq!(fable["pct"].as_f64(), Some(100.));
    assert_eq!(fable["resets_at"], future.as_str());
    assert_eq!(fable["countdown"], "3h 0m");
    assert!(fable.get("clock").is_some());
}

#[test]
fn no_limits_no_scoped_key() {
    let result = fetch_with_response(&windows_and(&json!({}))).unwrap();
    assert!(result.get("scoped").is_none());
}
