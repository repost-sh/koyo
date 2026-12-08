//! Accounts in the app (`docs/claude-accounts.md`): Claude accounts are driven by
//! `koyo-accounts` off the main thread (`service.rs`) and shared with the pool's devices
//! (`pool.rs`, `docs/hosts.md` 5.2), and manual Google Antigravity profiles live alongside them
//! (`google.rs`, `google_statusline.rs`). Google profiles are manual-only:
//! never read OAuth tokens, never call private endpoints, and never enter Claude's auto-switch.

mod auto;
mod button;
mod environment;
mod google;
mod google_cli;
mod google_ops;
mod google_statusline;
mod live;
mod mark;
mod model;
pub(crate) use google::{GoogleAccount, login_command as google_login_command};
pub use google_statusline::{ANTIGRAVITY_STATUSLINE, cli_main as antigravity_statusline_main};
pub(crate) use model::{Problem, Provider, Row, Slot, View};
mod panel;
mod poll;
mod pool;
#[cfg(test)]
pub(crate) use pool::TestPool;
mod reading;
mod remove;
pub use remove::ask as ask_remove;
mod service;
pub(crate) use service::Job;
#[cfg(feature = "visual-check")]
pub mod visual;
#[cfg(test)]
pub(crate) use service::TestEnv;
pub(crate) mod words;

use std::time::Duration;

use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, EventEmitter, Global, Task, Window,
};
use koyo_accounts::Env;
use koyo_accounts::env::{Clock as _, SystemClock};
use koyo_accounts::usage_store::due_candidate;
use koyo_agent::protocol::limits::AccountLimits;
use koyo_agent::protocol::methods::{AntigravityProfileConfig, ProviderStatus};

use crate::beat::is_frontmost;
use crate::menu::Trigger;
use crate::settings;

/// Emitted by [`Accounts`] only when the active Antigravity profile changes (`config.set`).
pub struct AntigravityProfileChanged;

/// The time, in seconds since the epoch: the accounts crate's clock.
pub fn now() -> f64 {
    SystemClock.now()
}

pub struct Accounts {
    view: View,
    /// The button, which the panel opens from.
    trigger: Trigger,
    /// What runs while Koyo manages Claude's login.
    running: Option<Running>,
    /// Manual Google Antigravity profiles and passive quota readings.
    google: google::GoogleState,
    /// The pool's Claude accounts, as the gateway gives them; `None` with no data folder.
    pool: Option<pool::Pool>,
}

impl EventEmitter<AntigravityProfileChanged> for Accounts {}

struct Running {
    service: service::Service,
    cadence: poll::Cadence,
    _looking: Task<()>,
}

struct TheAccounts {
    accounts: Entity<Accounts>,
    button: Entity<button::AccountsButton>,
}

impl Global for TheAccounts {}

/// Makes the accounts and their button, follows Manage Claude accounts, and loads Google profiles.
pub fn init(cx: &mut App) {
    let accounts = cx.new(|cx| {
        let data_dir =
            settings::data_dir().filter(|_| !cfg!(test) && !cfg!(feature = "visual-check"));
        let pool = data_dir
            .as_ref()
            .and_then(|data_dir| pool::follow(data_dir, cx));
        #[cfg(test)]
        let pool = (cx.try_global::<TestPool>())
            .map(|test| pool::stand_in(test.clone()))
            .or(pool);
        let mut state = Accounts {
            view: View::default(),
            trigger: Trigger::new("accounts-panel"),
            running: None,
            google: google::GoogleState::default(),
            pool,
        };
        if let Some(data_dir) = data_dir {
            state.start_google(google::GooglePaths::from_data_dir(&data_dir), cx);
        }
        state
    });
    let button = cx.new(|_| button::AccountsButton::new(accounts.clone()));
    cx.set_global(TheAccounts {
        accounts: accounts.clone(),
        button,
    });
    let follow = move |cx: &mut App| {
        let prefs = &settings::get(cx).accounts;
        let (manage, track_google_quota) = (prefs.manage, prefs.track_google_quota);
        accounts.update(cx, |accounts, cx| {
            accounts.follow(manage, cx);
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

/// What the button and the panel show, for agents (`control/exec/accounts.rs`).
pub(crate) fn view(cx: &App) -> &View {
    &cx.global::<TheAccounts>().accounts.read(cx).view
}

/// The sidebar foot's accounts button.
pub fn button(cx: &App) -> Option<AnyView> {
    cx.try_global::<TheAccounts>()
        .map(|the| the.button.clone().into())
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

/// Updates account metadata from the host's `providers.status` response.
pub fn providers_status_heard(statuses: &[ProviderStatus], cx: &mut App) {
    if let Some(entity) = try_accounts(cx) {
        entity.update(cx, |accounts, cx| accounts.providers_status_google(statuses, cx));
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

/// A window of Koyo's came to the front: the login is read if its reading is old.
pub fn window_activated(cx: &mut App) {
    if let Some(entity) = try_accounts(cx) {
        entity.update(cx, |accounts, cx| {
            accounts.look(cx);
            accounts.refresh_google_if_due(google_cli::GOOGLE_REFRESH_TTL_S, cx);
        });
    }
}

/// An Antigravity chat turn ended: refreshes Google quota through `agy --print /usage` if spaced.
pub fn antigravity_turn_ended(cx: &mut App) {
    if let Some(entity) = try_accounts(cx) {
        entity.update(cx, |accounts, cx| {
            accounts.refresh_google_if_due(google_cli::GOOGLE_TURN_REFRESH_MIN_S, cx);
        });
    }
}

/// A chat's response said how the account's limits stand: Claude feeds the accounts crate,
/// Antigravity feeds the passive Google quota cache (ready for native ACP `#1968`).
pub fn limits_heard(limits: &AccountLimits, cx: &mut App) {
    let Some(entity) = try_accounts(cx) else {
        return;
    };
    match limits.provider.as_str() {
        "claude" => {
            let live = reading::live_limits(limits);
            entity.update(cx, |accounts, cx| accounts.heard(live, cx));
        }
        "antigravity" => {
            entity.update(cx, |accounts, cx| accounts.heard_google_limits(limits, cx));
        }
        _ => {}
    }
}

impl Accounts {
    /// Makes `row`'s account the one in use (a click in the sidebar's Accounts panel): a Claude
    /// account Koyo keeps is switched to, which names it the pool's account in use too; one the
    /// pool alone knows is named the account in use for every device, the Mac's login left as it
    /// is; a Google profile is switched to.
    pub(super) fn pick(&mut self, row: &Row, cx: &mut Context<Self>) {
        match row.provider {
            Provider::Anthropic if row.kept() => self.ask(Job::Switch(row.slot()), cx),
            Provider::Anthropic => {
                if let Some(key) = &row.key {
                    self.choose(key);
                }
            }
            Provider::Google => self.switch_google(&row.number, cx),
        }
    }

    /// Starts or stops Claude management with Manage Claude accounts; preserves Google rows.
    fn follow(&mut self, manage: bool, cx: &mut Context<Self>) {
        self.follow_auto(cx);
        match (manage, self.running.is_some()) {
            (true, false) => {
                self.running = Some(Running {
                    service: service::Service::start(cx),
                    cadence: poll::Cadence::default(),
                    _looking: cx.spawn(async move |this, cx| {
                        while let Ok(Some(wait)) = this.update(cx, |accounts, cx| {
                            let open = accounts.trigger.is_open(cx);
                            (accounts.running.as_ref()).map(|running| {
                                let next = (running.service.on_hand())
                                    .then(|| running.cadence.next_look(now(), open));
                                next.map_or(poll::OTHERS_EVERY, |next| next.min(poll::OTHERS_EVERY))
                            })
                        }) {
                            cx.background_executor()
                                .timer(Duration::from_secs_f64(wait))
                                .await;
                            if this.update(cx, Accounts::look).is_err() {
                                return;
                            }
                        }
                    }),
                });
            }
            (false, true) => {
                self.running = None;
                let mut rows = std::mem::take(&mut self.view.rows);
                rows.retain(|row| row.provider != Provider::Anthropic);
                self.view = View {
                    rows,
                    ..View::default()
                };
                if self.view.rows.is_empty() {
                    self.trigger.close(cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// The Claude accounts can be read now, once the login shell has said where Claude Code keeps
    /// the login: the cadence's first look.
    fn made(&mut self, env: Env, cx: &mut Context<Self>) {
        if let Some(running) = &mut self.running {
            running.service.on(env);
            self.look(cx);
            self.pool_moved(&koyo_accounts::pool::PoolView::default(), true, cx);
            self.follow_auto(cx);
        }
    }

    /// Hands Claude's switcher `job`, while Koyo manages Claude accounts and once it can be asked.
    pub(crate) fn ask(&mut self, job: Job, cx: &mut Context<Self>) {
        let Some(running) = &mut self.running else {
            return;
        };
        if !running.service.on_hand() {
            return;
        }
        if let Some(doing) = job.doing() {
            if self.view.doing.is_some() {
                return;
            }
            self.view.doing = Some(doing);
            cx.notify();
        }
        if matches!(job, Job::Switch(_)) {
            running.cadence.active_asked(now());
        }
        running.service.ask(job);
        self.work(cx);
    }

    /// Reads the Claude accounts the cadence says are due (never touches Google accounts).
    fn look(&mut self, cx: &mut Context<Self>) {
        let focused = is_frontmost(cx);
        let open = self.trigger.is_open(cx);
        let measured = self.view.active().and_then(|row| row.measured_at);
        let Some(running) = (self.running.as_mut()).filter(|running| running.service.on_hand())
        else {
            return;
        };
        let now = now();
        let due = running.cadence.due(now, focused, measured, open);
        let other = due.other.then(|| {
            let others: Vec<&str> = self
                .view
                .rows_for(Provider::Anthropic)
                .filter(|row| !row.active && row.switchable && row.kept())
                .map(|row| row.number.as_str())
                .collect();
            due_candidate(&others, &running.service.entries, now)
        });
        let other = other.flatten();
        if due.active || other.is_some() {
            let active = due.active;
            self.ask(Job::Read { active, other }, cx);
        }
    }

    /// Opens the panel over the button, or closes it; open, another Claude account is read if due.
    fn toggle_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (me, view) = (cx.entity(), self.view.clone());
        self.trigger.toggle_panel(
            |cx| cx.new(|cx| panel::AccountsPanel::new(&me, view, cx)),
            window,
            cx,
        );
        if self.trigger.is_open(cx) {
            self.look(cx);
            self.refresh_google_if_due(google_cli::GOOGLE_REFRESH_TTL_S, cx);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
