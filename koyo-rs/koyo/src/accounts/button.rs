//! What the accounts' button shows (`docs/claude-accounts.md` 6), the left half of the glass
//! capsule at the right of the sidebar's foot, the + its right half (`shell/sidebar/foot.rs`):
//! when one provider is active, a single usage ring; when several are (Claude and Google, say),
//! one compact `[provider icon + ring]` gauge for each, side by side. The button is the foot's,
//! on glass `AppKit` draws, which hears its press (`shell/glass.rs`): it opens the unified
//! Accounts panel over it (`toggle_panel`), what's shown here measured for that.

use super::model::{LINE, Provider, Row, View};
use super::{Accounts, panel};
use crate::providers;
use crate::ring::ring;
use crate::theme::{self, Palette};
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Window, div, px,
};

/// The usage ring of one provider's account, and the room before and after the gauges of
/// several.
const RING: f32 = 17.;
const GAUGES_SIDE: f32 = 12.;

/// Usage above which a Google quota ring turns amber/red.
const GOOGLE_LINE: f64 = 95.;

pub struct AccountsButton {
    accounts: Entity<Accounts>,
}

impl AccountsButton {
    pub fn new(accounts: Entity<Accounts>) -> Self {
        AccountsButton { accounts }
    }
}

fn provider_icon_id(provider: Provider) -> &'static str {
    match provider {
        Provider::Anthropic => providers::CLAUDE,
        Provider::Google => providers::GEMINI,
    }
}

fn provider_label(provider: Provider) -> &'static str {
    match provider {
        Provider::Anthropic => "Claude",
        Provider::Google => "Google",
    }
}

fn provider_line(provider: Provider) -> f64 {
    match provider {
        Provider::Anthropic => LINE,
        Provider::Google => GOOGLE_LINE,
    }
}

fn provider_gauge(provider: Provider, row: &Row, now: f64, p: Palette, cx: &App) -> Div {
    let used = row.primary_bar().and_then(|bar| bar.used(now));
    let colour = panel::level(used, provider_line(provider), p.text, p);
    div()
        .debug_selector(move || format!("accounts-gauge-{provider:?}"))
        .flex()
        .items_center()
        .gap(px(3.))
        .child(providers::icon(provider_icon_id(provider), 11., cx))
        .child(
            ring(used.map_or(0, |used| used.round() as u8))
                .size(px(13.))
                .text_color(colour),
        )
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
                let name = provider_label(*provider);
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
    [Provider::Anthropic, Provider::Google]
        .into_iter()
        .filter_map(|provider| view.in_use_for(provider).map(|row| (provider, row)))
        .collect()
}

/// What the button says of `view`'s accounts in its tooltip.
pub(super) fn tip(view: &View) -> SharedString {
    tooltip_text(&gauged(view), super::now())
}

/// What the button shows of `view`: one provider's usage ring, or each provider's gauge side by
/// side, the room of the capsule's end round them.
pub(super) fn drawn(view: &View, cx: &App) -> AnyElement {
    let p = theme::palette(cx);
    let now = super::now();
    let active = gauged(view);
    if active.len() >= 2 {
        return (div().flex().items_center().px(px(GAUGES_SIDE)).gap(px(6.)))
            .children(
                active
                    .into_iter()
                    .map(|(provider, row)| provider_gauge(provider, row, now, p, cx)),
            )
            .into_any_element();
    }
    let (provider, used) = match active.first() {
        Some((provider, row)) => (*provider, row.primary_bar().and_then(|bar| bar.used(now))),
        None => (Provider::Anthropic, None),
    };
    let colour = panel::level(used, provider_line(provider), p.text, p);
    ring(used.map_or(0, |used| used.round() as u8))
        .size(px(RING))
        .text_color(colour)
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
