//! What the accounts' button shows (`docs/claude-accounts.md` 6), the left half of the glass
//! capsule at the right of the sidebar's foot, the + its right half (`shell/sidebar/foot.rs`):
//! a single fixed-width usage gauge icon reflecting the highest utilization across all active
//! providers, so adding providers never crowds the foot bar. Hovering lists every active provider
//! and pressing opens the unified Accounts panel (`toggle_panel`).

use super::model::{Provider, Row, UsageLevel, View};
use super::{Accounts, panel};
use crate::ring::usage_gauge;
use crate::theme::{self, on_mac};
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Window, div, px,
};

/// The usage gauge icon's size inside its half of the capsule.
const GAUGE: f32 = on_mac(20.5);

pub struct AccountsButton {
    accounts: Entity<Accounts>,
}

impl AccountsButton {
    pub fn new(accounts: Entity<Accounts>) -> Self {
        AccountsButton { accounts }
    }
}

/// Picks the most urgent reading across active providers (highest severity, then highest percent).
fn peak_reading(active: &[(Provider, &Row)], now: f64) -> (Provider, Option<f64>) {
    let mut best = (Provider::Anthropic, None);
    let mut best_rank = (UsageLevel::Unknown, -1.0_f64);
    for &(provider, row) in active {
        let used = row.primary_bar().and_then(|bar| bar.used(now));
        let rank = (UsageLevel::of(used, provider.warning_line()), used.unwrap_or(-1.0));
        if rank > best_rank {
            best = (provider, used);
            best_rank = rank;
        }
    }
    best
}

fn tooltip_text(active: &[(Provider, &Row)], now: f64) -> SharedString {
    match active {
        [] => "Accounts".into(),
        [(_, row)] => match row.primary_bar().and_then(|bar| bar.used(now)) {
            Some(used) => format!("{}: {used:.0}% used", row.email).into(),
            None => row.email.clone(),
        },
        many => many
            .iter()
            .map(|(provider, row)| {
                let name = provider.label();
                match row.primary_bar().and_then(|bar| bar.used(now)) {
                    Some(used) => format!("{name} ({}): {used:.0}% used", row.email),
                    None => format!("{name} ({})", row.email),
                }
            })
            .collect::<Vec<_>>()
            .join(" · ")
            .into(),
    }
}

/// The account the button gauges for each provider that has one: the account in use, as the
/// panel's dot marks it.
pub(super) fn gauged(view: &View) -> Vec<(Provider, &Row)> {
    Provider::ALL
        .into_iter()
        .filter_map(|provider| view.in_use_for(provider).map(|row| (provider, row)))
        .collect()
}

/// What the button says of `view`'s accounts in its tooltip.
pub(super) fn tip(view: &View) -> SharedString {
    tooltip_text(&gauged(view), super::now())
}

/// What the button shows of `view`: one crisp usage gauge icon reflecting the peak usage across
/// active providers.
pub(super) fn drawn(view: &View, cx: &App) -> AnyElement {
    let p = theme::palette(cx);
    let now = super::now();
    let active = gauged(view);
    let (provider, used) = peak_reading(&active, now);
    let colour = panel::level(used, provider.warning_line(), p.text, p);
    let percent = used.map_or(0, |value| value.clamp(0., 100.).round() as u8);
    div()
        .debug_selector(|| "accounts-usage-button".to_owned())
        .flex()
        .items_center()
        .justify_center()
        .child(usage_gauge(percent).size(px(GAUGE)).text_color(colour))
        .into_any_element()
}

impl Render for AccountsButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accounts = self.accounts.read(cx);
        if accounts.view.rows.is_empty() {
            return div().into_any_element();
        }
        let drawn = drawn(&accounts.view, cx);
        accounts.trigger.measures(drawn).into_any_element()
    }
}
