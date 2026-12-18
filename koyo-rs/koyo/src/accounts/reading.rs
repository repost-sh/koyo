//! A Claude account of the pool's made into the panel's row: its last reading's windows as bars,
//! the week first, then the five hours, then each limit of some models alone, named by the models
//! known to count toward it.

use gpui_kit::SharedString;
use koyo_accounts::pool::{Email, PoolUsage, Scope, SetupToken, Window};

use super::model::{Bar, FIVE_HOURS, MODEL_LIMIT, Provider, Row, WEEKLY};

/// `window`'s bar, `label`led. It doesn't roll on past its reset: a Claude window starts again at
/// the next message.
fn bar(label: impl Into<SharedString>, window: Window) -> Bar {
    Bar {
        label: label.into(),
        percent: Some(window.utilization * 100.),
        resets_at: Some(window.resets_at),
        rolls_every: None,
    }
}

/// What `scope`'s bar is called: the models known to count toward it, or [`MODEL_LIMIT`] while
/// none is.
fn scope_label(scope: &Scope) -> String {
    if scope.models.is_empty() {
        MODEL_LIMIT.to_owned()
    } else {
        (scope.models.iter().map(String::as_str)).collect::<Vec<_>>().join(", ")
    }
}

/// The 7 days' bar, the 5 hours' when the reading has them, then each limit of some models
/// alone's.
pub fn bars(usage: &PoolUsage) -> Vec<Bar> {
    let windows = [(WEEKLY, usage.seven_day), (FIVE_HOURS, usage.five_hour)];
    let windows = (windows.into_iter()).filter_map(|(label, window)| Some(bar(label, window?)));
    let scopes = (usage.scopes.iter()).map(|scope| bar(scope_label(scope), scope.window));
    windows.chain(scopes).collect()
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
    fn the_week_comes_first_then_the_five_hours_when_reported_then_each_models_limit() {
        let week = |used: f64| Window {
            utilization: used,
            resets_at: 1_800_100_000.,
        };
        let scope = |id: &str, models: &[&str]| Scope {
            id: id.to_owned(),
            window: week(0.7),
            models: models.iter().map(|&model| model.to_owned()).collect(),
        };
        let reading = PoolUsage {
            measured_at: 1_800_000_000.,
            five_hour: Some(Window {
                utilization: 0.12,
                resets_at: 1_800_010_000.,
            }),
            seven_day: Some(week(0.415)),
            scopes: vec![
                scope("264d05e766ec", &["Opus 5.5", "Fable 5.2"]),
                scope("9f1c2a7b3e44", &[]),
            ],
        };
        let bars = bars(&reading);
        let labels: Vec<&str> = bars.iter().map(|bar| bar.label.as_ref()).collect();
        assert_eq!(labels, ["7 days", "5 hours", "Fable 5.2, Opus 5.5", "Model limit"]);
        let percents: Vec<String> = bars.iter().map(super::super::words::percent).collect();
        assert_eq!(percents, ["42%", "12%", "70%", "70%"]);
        let week_alone = PoolUsage {
            five_hour: None,
            scopes: Vec::new(),
            ..reading
        };
        assert_eq!(super::bars(&week_alone).len(), 1, "a missing five hours is no bar");
    }
}
