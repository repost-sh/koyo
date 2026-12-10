//! Part of the port of claude-swap's `oauth.py` (0fe22a8): the usage endpoint's answer
//! normalised (`build_usage_result`, `_reported_window`, `_window_entry`, per-model `limits[]`),
//! which a chat's reply's windows are read through as that answer (`headers.rs`). The endpoint
//! itself is never asked (`oauth/mod.rs` says why).

use serde_json::{Map, Value};

use super::reset::format_reset_value;
use super::value::{py_float, py_number, truthy, truthy_at};

/// A reported window that can't be read as a measurement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidUsageResponse(pub String);

/// Why an answer couldn't be normalised: cswap's exceptions, by what reading it raised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NormaliseError {
    /// `_InvalidUsageResponse`.
    BadResponse(String),
    /// Any other exception, by its type name (`ValueError`, `TypeError`, ...).
    Other(&'static str),
}

impl std::fmt::Display for NormaliseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NormaliseError::BadResponse(why) => write!(f, "bad response: {why}"),
            NormaliseError::Other(name) => f.write_str(name),
        }
    }
}

impl From<InvalidUsageResponse> for NormaliseError {
    fn from(invalid: InvalidUsageResponse) -> NormaliseError {
        NormaliseError::BadResponse(invalid.0)
    }
}

/// The raw `five_hour`/`seven_day` window, or `None` when absent.
///
/// Absent is missing or `null`: a limit the account doesn't have (a verified Ultra account
/// reports `five_hour: null`). `{}` is absent too, a compatibility exception for the falsy
/// check this replaces. Any other non-object is a malformed answer.
///
/// # Errors
/// [`InvalidUsageResponse`] for a window that isn't an object or `null`.
fn reported_window<'a>(
    data: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a Map<String, Value>>, InvalidUsageResponse> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(window)) => Ok((!window.is_empty()).then_some(window)),
        Some(_) => Err(InvalidUsageResponse(format!(
            "{key} must be an object or null"
        ))),
    }
}

/// One reported window normalised to `{"pct", "resets_at", "countdown", "clock"}`.
///
/// `utilization: null` (Claude Code's usage schema allows it) keeps the window with `pct` null,
/// unknown rather than zero, and any `resets_at`. A missing, boolean, string, non-finite or
/// negative `utilization` fails the whole reading: dropping the window would let the other one
/// pass as a complete reading.
///
/// # Errors
/// [`NormaliseError::BadResponse`] for an unusable `utilization`, or the reset's
/// [`NormaliseError::Other`].
fn window_entry(key: &str, window: &Map<String, Value>, now: f64) -> Result<Value, NormaliseError> {
    let Some(pct) = window.get("utilization") else {
        return Err(InvalidUsageResponse(format!("{key}.utilization is missing")).into());
    };
    let valid =
        pct.is_null() || super::value::number(pct).is_some_and(|pct| pct.is_finite() && pct >= 0.);
    if !valid {
        return Err(InvalidUsageResponse(format!(
            "{key}.utilization must be null or a finite non-negative number"
        ))
        .into());
    }
    let mut entry = Map::new();
    entry.insert("pct".to_owned(), pct.clone());
    if let Some(resets_at) = window.get("resets_at").filter(|v| truthy(v)) {
        with_reset(&mut entry, resets_at, now)?;
    }
    Ok(Value::Object(entry))
}

/// `resets_at` and its fetch-time `countdown` and `clock` into `entry`.
fn with_reset(
    entry: &mut Map<String, Value>,
    resets_at: &Value,
    now: f64,
) -> Result<(), NormaliseError> {
    let (countdown, clock) =
        format_reset_value(resets_at, now).map_err(|error| NormaliseError::Other(error.kind()))?;
    entry.insert("resets_at".to_owned(), resets_at.clone());
    entry.insert("countdown".to_owned(), Value::from(countdown));
    entry.insert("clock".to_owned(), Value::from(clock));
    Ok(())
}

/// The usage endpoint's answer normalised to the shape everything else reads: `five_hour` and
/// `seven_day` through [`reported_window`] and [`window_entry`], `spend` from `extra_usage`,
/// and `scoped` from the `weekly_scoped` entries of `limits[]`. `None` with nothing in it.
///
/// # Errors
/// A malformed window fails the whole reading.
pub fn build_usage_result(data: &Value, now: f64) -> Result<Option<Value>, NormaliseError> {
    let data = match data {
        Value::Object(data) => data,
        Value::Array(_) | Value::String(_) => return Err(NormaliseError::Other("AttributeError")),
        _ => return Err(NormaliseError::Other("TypeError")),
    };
    log::debug!(
        "Usage API response: {}",
        serde_json::to_string_pretty(data).unwrap_or_default()
    );
    let mut result = Map::new();
    for key in ["five_hour", "seven_day"] {
        if let Some(window) = reported_window(data, key)? {
            result.insert(key.to_owned(), window_entry(key, window, now)?);
        }
    }
    if let Some(spend) = spend_entry(data.get("extra_usage"), now)? {
        result.insert("spend".to_owned(), spend);
    }
    if let Some(Value::Array(limits)) = data.get("limits") {
        let mut scoped = Vec::new();
        for limit in limits.iter().filter_map(Value::as_object) {
            let name = limit
                .get("scope")
                .and_then(Value::as_object)
                .and_then(|scope| scope.get("model"))
                .and_then(Value::as_object)
                .and_then(|model| model.get("display_name"))
                .filter(|name| truthy(name));
            let pct = limit.get("percent").and_then(py_number);
            let (Some(name), Some(pct)) = (name, pct) else {
                continue;
            };
            let mut entry = Map::new();
            entry.insert("name".to_owned(), name.clone());
            entry.insert("pct".to_owned(), Value::from(pct));
            if let Some(resets_at) = limit.get("resets_at").filter(|v| truthy(v)) {
                with_reset(&mut entry, resets_at, now)?;
            }
            scoped.push(Value::Object(entry));
        }
        if !scoped.is_empty() {
            result.insert("scoped".to_owned(), Value::Array(scoped));
        }
    }
    Ok((!result.is_empty()).then_some(Value::Object(result)))
}

/// The pay-as-you-go spend line from `extra_usage`, when enabled and complete.
///
/// Claude Code returns nullable `used_credits`, `monthly_limit` (null is unlimited) and
/// `utilization`; the line needs all three, so a null skips just the spend entry.
fn spend_entry(extra: Option<&Value>, now: f64) -> Result<Option<Value>, NormaliseError> {
    let Some(extra) = extra.filter(|v| truthy(v)) else {
        return Ok(None);
    };
    let Some(extra) = extra.as_object() else {
        return Err(NormaliseError::Other("AttributeError"));
    };
    if !truthy_at(extra.get("is_enabled")) {
        return Ok(None);
    }
    let field = |key: &str| extra.get(key).filter(|v| !v.is_null());
    let (Some(used), Some(limit), Some(utilization)) = (
        field("used_credits"),
        field("monthly_limit"),
        field("utilization"),
    ) else {
        return Ok(None);
    };
    let parsed = (py_float(used), py_float(limit), py_float(utilization));
    let (Some(used), Some(limit), Some(pct)) = parsed else {
        log::debug!("extra_usage parse failed: a field isn't a number");
        return Ok(None);
    };
    let mut entry = Map::new();
    entry.insert("used".to_owned(), Value::from(used / 100.));
    entry.insert("limit".to_owned(), Value::from(limit / 100.));
    entry.insert("pct".to_owned(), Value::from(pct));
    entry.insert(
        "currency".to_owned(),
        extra
            .get("currency")
            .cloned()
            .unwrap_or_else(|| Value::from("USD")),
    );
    if let Some(resets_at) = extra.get("resets_at").filter(|v| truthy(v))
        && with_reset(&mut entry, resets_at, now).is_err()
    {
        log::debug!("extra_usage parse failed: unreadable resets_at");
        return Ok(None);
    }
    Ok(Some(Value::Object(entry)))
}
