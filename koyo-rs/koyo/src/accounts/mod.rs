//! Accounts in the app: the pool's Claude accounts (`pool.rs`), each with the token
//! `claude setup-token` printed for it, one of them the account in use that every device's chats
//! and terminals run as, each with the last reading a chat on any device gave of it, which the
//! gateway of the device the chat runs on records (`reading.rs`); and manual Google Antigravity
//! profiles beside them (`google.rs`, `google_statusline.rs`), which never read OAuth tokens,
//! never call private endpoints and never enter the pool.

mod button;
mod google;
mod google_cli;
mod google_ops;
mod google_statusline;
mod grok;
mod grok_billing;
mod grok_cli;
mod mark;
mod model;
mod quota;
pub(crate) use google::{GoogleAccount, login_command as google_login_command};
pub use google_statusline::{ANTIGRAVITY_STATUSLINE, cli_main as antigravity_statusline_main};
pub(crate) use model::{Provider, Row, View};
mod panel;
pub(crate) use panel::dot;
mod pool;
mod reading;
pub(crate) use reading::row;
mod remove;
pub use remove::ask as ask_remove;
#[cfg(feature = "visual-check")]
pub mod visual;
pub(crate) mod words;

use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, Global,
    SharedString, Subscription, Window,
};
use koyo_agent::limits::AccountLimits;
use koyo_agent::methods::{AntigravityProfileConfig, ProviderStatus};

use crate::menu::Trigger;
use crate::settings;

/// Emitted by [`Accounts`] only when the active Antigravity profile changes (`config.set`).
pub struct AntigravityProfileChanged;

/// The time, in seconds since the epoch.
pub fn now() -> f64 {
    (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0., |since| since.as_secs_f64())
}

/// What comes once a switch is taken, or why it wasn't.
pub(crate) type Switched = Pin<Box<dyn Future<Output = Result<(), SharedString>>>>;

pub struct Accounts {
    view: View,
    /// The button, which the panel opens from.
    trigger: Trigger,
    /// Manual Google Antigravity profiles and passive quota readings.
    google: google::GoogleState,
    /// Grok (`SpaceXSI`) local account and cached usage readings.
    grok: grok::GrokState,
    /// The pool's Claude accounts, as the gateway gives them; `None` with no data folder.
    pool: Option<pool::Pool>,
}

impl EventEmitter<AntigravityProfileChanged> for Accounts {}

struct TheAccounts {
    accounts: Entity<Accounts>,
    button: Entity<button::AccountsButton>,
}

impl Global for TheAccounts {}

/// Makes the accounts and their button, follows the pool, and loads Google profiles.
pub fn init(cx: &mut App) {
    let accounts = cx.new(|cx| {
        let data_dir =
            settings::data_dir().filter(|_| !cfg!(test) && !cfg!(feature = "visual-check"));
        let pool = data_dir
            .as_ref()
            .and_then(|data_dir| pool::follow(data_dir, cx));
        let mut state = Accounts {
            view: View::default(),
            trigger: Trigger::new("accounts-panel"),
            google: google::GoogleState::default(),
            grok: grok::GrokState::default(),
            pool,
        };
        if let Some(data_dir) = data_dir {
            state.start_google(google::GooglePaths::from_data_dir(&data_dir), cx);
            state.start_grok(&data_dir, cx);
        }
        state
    });
    let button = cx.new(|_| button::AccountsButton::new(accounts.clone()));
    cx.set_global(TheAccounts {
        accounts: accounts.clone(),
        button,
    });
    let follow = move |cx: &mut App| {
        let track_google_quota = settings::get(cx).accounts.track_google_quota;
        accounts.update(cx, |accounts, cx| {
            accounts.follow_google_quota(track_google_quota, cx);
        });
    };
    follow(cx);
    settings::observe_app(cx, follow).detach();
}

pub fn accounts(cx: &App) -> Entity<Accounts> {
    cx.global::<TheAccounts>().accounts.clone()
}

/// The accounts entity if initialized (tests that skip `accounts::init` get `None`).
pub fn try_accounts(cx: &App) -> Option<Entity<Accounts>> {
    cx.try_global::<TheAccounts>()
        .map(|the| the.accounts.clone())
}

/// The sidebar foot's accounts button.
/// What it shows, while there's an account to show: none with none, which leaves the foot without
/// the button.
pub fn button(cx: &App) -> Option<AnyView> {
    let the = cx.try_global::<TheAccounts>()?;
    let shows = !the.accounts.read(cx).view.rows.is_empty();
    shows.then(|| the.button.clone().into())
}

/// Has `changed` hear, as the accounts change, the button while there's one (`button`) and what
/// its tooltip says (`button_tip`): what shows the foot need draw again only as the button comes
/// or goes, not as each account's usage moves. None with no accounts.
pub fn follow_button<T: 'static>(
    cx: &mut Context<T>,
    changed: impl Fn(&mut T, (Option<AnyView>, SharedString), &mut Context<T>) + 'static,
) -> Option<Subscription> {
    let accounts = try_accounts(cx)?;
    Some(cx.observe(&accounts, move |this, _, cx| {
        let said = (button(cx), button_tip(cx));
        changed(this, said, cx);
    }))
}

/// What the button's tooltip says of the accounts.
pub fn button_tip(cx: &App) -> SharedString {
    try_accounts(cx).map_or_else(|| "Accounts".into(), |accounts| button::tip(&accounts.read(cx).view))
}

/// Opens the accounts' panel over the button, or closes it, as the button's pressed.
pub fn toggle_panel(window: &mut Window, cx: &mut App) {
    if let Some(accounts) = try_accounts(cx) {
        accounts.update(cx, |accounts, cx| accounts.toggle_panel(window, cx));
    }
}

/// Active isolated Antigravity profile for `config.set`, or `None` for system `~/.gemini`.
pub fn active_antigravity_profile(cx: &App) -> Option<AntigravityProfileConfig> {
    let mut profile = cx
        .try_global::<TheAccounts>()
        .and_then(|the| the.accounts.read(cx).google.active_profile())?;
    if profile.auth_method.is_none() {
        profile.auth_method = settings::get(cx).antigravity_auth_method;
    }
    Some(profile)
}

/// Updates account metadata from the host's `ListProviders` response.
pub fn providers_status_heard(statuses: &[ProviderStatus], cx: &mut App) {
    if let Some(entity) = try_accounts(cx) {
        entity.update(cx, |accounts, cx| {
            accounts.providers_status_google(statuses, cx);
            accounts.providers_status_grok(statuses, cx);
        });
    }
}

/// Saved manual Google accounts for Settings → Accounts (borrowed, zero clone).
pub(crate) fn google_accounts(cx: &App) -> &[GoogleAccount] {
    &cx.global::<TheAccounts>()
        .accounts
        .read(cx)
        .google
        .store
        .accounts
}

/// Last Google-specific notice or error for Settings → Accounts.
pub(crate) fn google_said(cx: &App) -> Option<&str> {
    cx.global::<TheAccounts>()
        .accounts
        .read(cx)
        .google
        .said
        .as_deref()
}

/// The person looks at the accounts, a window of Koyo's come to the front or their phone
/// following them: Google's and Grok's quotas are read if their readings are old.
pub fn looked_at(cx: &mut App) {
    if let Some(entity) = try_accounts(cx) {
        entity.update(cx, Accounts::refresh_local_quotas);
    }
}

/// A chat turn ended for `provider`: refreshes its quota if spaced.
pub fn turn_ended(provider: &str, cx: &mut App) {
    let Some(entity) = try_accounts(cx) else {
        return;
    };
    if provider == crate::providers::ANTIGRAVITY {
        entity.update(cx, |accounts, cx| {
            accounts.refresh_google_if_due(quota::TURN_REFRESH_MIN_S, cx);
        });
    } else if provider == crate::providers::GROK {
        entity.update(cx, |accounts, cx| {
            accounts.refresh_grok_if_due(quota::TURN_REFRESH_MIN_S, cx);
        });
    }
}

/// A chat's response said how the account's limits stand, the chat running on this Mac or
/// not (`here`): Antigravity's are this Mac's Google login's, so only a chat here feeds the
/// passive Google quota cache (ready for native ACP `#1968`). Claude's are the reading of the
/// account the chat's process was started as, which the device the chat runs on records in the
/// pool, whether or not a window watches it: the window shows the pool's.
pub fn limits_heard(limits: &AccountLimits, here: bool, cx: &mut App) {
    let Some(entity) = try_accounts(cx) else {
        return;
    };
    if limits.provider == "antigravity" && here {
        entity.update(cx, |accounts, cx| accounts.heard_google_limits(limits, cx));
    }
}

impl Accounts {
    /// The accounts as the button and the panel show them, for agents and the person's own devices
    /// (`control/accounts.rs`).
    pub(crate) fn shown(&self) -> &View {
        &self.view
    }

    /// Makes `row`'s account the one in use (a click on its row in the sidebar's Accounts panel,
    /// or in Settings → Accounts, over the window `over`), telling the person over `over` when it
    /// wasn't taken.
    pub(crate) fn pick(&mut self, row: &Row, over: AnyWindowHandle, cx: &mut Context<Self>) {
        let switched = self.switch(row, cx);
        cx.spawn(async move |_, cx| {
            if let Err(why) = switched.await {
                cx.update(|cx| told("Couldn't switch accounts", &why, over, cx));
            }
        })
        .detach();
    }

    /// Makes `row`'s account the one in use: a Claude account for every device of the pool, once
    /// the gateway took it; a Google profile here, at once.
    pub(crate) fn switch(&mut self, row: &Row, cx: &mut Context<Self>) -> Switched {
        if let Some(email) = &row.key {
            return Box::pin(self.choose(email));
        }
        if row.provider == Provider::Google {
            self.switch_google(&row.number, cx);
        }
        Box::pin(std::future::ready(Ok(())))
    }

    /// Opens the panel over the button, or closes it; open, quotas are read if due.
    fn toggle_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (me, view, over) = (cx.entity(), self.view.clone(), window.window_handle());
        self.trigger.toggle_panel(
            |cx| cx.new(|cx| panel::AccountsPanel::new(&me, view, over, cx)),
            window,
            cx,
        );
        if self.trigger.is_open(cx) {
            self.refresh_local_quotas(cx);
        }
    }

    fn refresh_local_quotas(&mut self, cx: &mut Context<Self>) {
        self.refresh_google_if_due(quota::REFRESH_TTL_S, cx);
        self.refresh_grok_if_due(quota::REFRESH_TTL_S, cx);
    }
}

/// Tells the person over the window `over` that what they asked didn't happen, `what`, and
/// why.
fn told(what: &str, why: &SharedString, over: AnyWindowHandle, cx: &mut App) {
    let alert = |_, window: &mut Window, cx: &mut App| {
        crate::modal::alert(what.to_owned(), why.clone(), window, cx);
    };
    if over.update(cx, alert).is_err() {
        log::warn!("{what}, with no window to say so: {why}");
    }
}

#[cfg(test)]
pub(crate) mod tests;
