//! The accounts' button (`docs/claude-accounts.md` 6), in the room at the left of the sidebar's
//! foot that keeps the space marks centred against the + on the right. When one provider is
//! active, it shows a single usage ring; when multiple providers are active (e.g. Claude and
//! Google), it shows one compact `[provider icon + ring]` gauge per provider side by side. A
//! press opens the unified Accounts panel over it.

use super::model::{Provider, Row, View};
use super::{Accounts, panel};
use crate::providers;
use crate::ring::ring;
use crate::theme::{self, Palette};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

/// Usage threshold above which a Google quota ring turns amber/red (never triggers auto-switch).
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

fn provider_line(provider: Provider, view: &View) -> f64 {
    match provider {
        Provider::Anthropic => view.line(),
        Provider::Google => GOOGLE_LINE,
    }
}

fn provider_gauge(provider: Provider, row: &Row, view: &View, now: f64, p: Palette) -> Div {
    let used = row.primary_bar().and_then(|bar| bar.used(now));
    let colour = panel::level(used, provider_line(provider, view), p.text, p);
    div()
        .debug_selector(move || format!("accounts-gauge-{provider:?}"))
        .flex()
        .items_center()
        .gap(px(3.))
        .child(providers::icon(provider_icon_id(provider), 11.))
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
/// panel's dot marks it, even one only another device keeps.
pub(super) fn gauged(view: &View) -> Vec<(Provider, &Row)> {
    [Provider::Anthropic, Provider::Google]
        .into_iter()
        .filter_map(|provider| view.in_use_for(provider).map(|row| (provider, row)))
        .collect()
}

/// The button as `view` has it.
pub(super) fn drawn(view: &View, cx: &App) -> AnyElement {
    let p = theme::palette(cx);
    let now = super::now();
    let active = gauged(view);
    let tip = tooltip_text(&active, now);
    let base = div()
        .id("accounts-button")
        .debug_selector(|| "accounts-button".to_owned())
        .h(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |button| button.bg(p.hover))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
    if active.len() >= 2 {
        return base
            .px(px(5.))
            .gap(px(6.))
            .children(
                active
                    .into_iter()
                    .map(|(provider, row)| provider_gauge(provider, row, view, now, p)),
            )
            .into_any_element();
    }
    let (provider, used) = match active.first() {
        Some((provider, row)) => (*provider, row.primary_bar().and_then(|bar| bar.used(now))),
        None => (Provider::Anthropic, None),
    };
    let colour = panel::level(used, provider_line(provider, view), p.text, p);
    base.w(px(24.))
        .child(
            ring(used.map_or(0, |used| used.round() as u8))
                .size(px(16.))
                .text_color(colour),
        )
        .into_any_element()
}

impl Render for AccountsButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accounts = self.accounts.read(cx);
        if accounts.running.is_none() && accounts.view.rows.is_empty() {
            return div().into_any_element();
        }
        accounts
            .trigger
            .wraps(drawn(&accounts.view, cx), |_, window, cx| {
                cx.stop_propagation();
                super::accounts(cx).update(cx, |accounts, cx| accounts.toggle_panel(window, cx));
            })
            .into_any_element()
    }
}
