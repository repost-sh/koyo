//! What the button and the panel show of the accounts (`docs/claude-accounts.md` 4, 6), from the
//! accounts crate's snapshot as it was: countdowns and a weekly window past its reset are worked
//! out when drawn, never stored.

use gpui_kit::SharedString;
use koyo_accounts::autoswitch::DEFAULT_THRESHOLD;
use koyo_accounts::pace::{AHEAD_THRESHOLD_PCT, WEEKLY_PERIOD_S};
use koyo_accounts::pool::AccountKey;

/// One window's bar: a weekly or 5-hour rolling window, or a model's own limit.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    /// "7 days", "5 hours", or the model's name as the usage endpoint gives it ("Fable").
    pub label: SharedString,
    /// Percent used; `None` for `utilization: null`, shown as "?", never 0 %.
    pub percent: Option<f64>,
    /// When the window resets, in seconds since the epoch.
    pub resets_at: Option<f64>,
    /// Where even use of the window would have it, in percent, as of the reading as its percent
    /// is (the crate's pace); `None` just after it resets.
    pub pace: Option<f64>,
    /// Rolling duration of this window in seconds (e.g. 7 days or 5 hours).
    pub period_s: f64,
}

impl Bar {
    /// The bar as of `now`: a window whose reset has passed has started again, empty,
    /// and resets a whole number of periods later (claude-swap 1d38e67).
    pub fn as_of(&self, now: f64) -> Bar {
        match self.resets_at {
            Some(resets) if resets <= now => {
                let period = if self.period_s > 0. {
                    self.period_s
                } else {
                    WEEKLY_PERIOD_S
                };
                let cycles = ((now - resets) / period).floor() + 1.;
                Bar {
                    percent: Some(0.),
                    resets_at: Some(resets + cycles * period),
                    pace: None,
                    ..self.clone()
                }
            }
            _ => self.clone(),
        }
    }

    /// How much of the window is used as of `now`, past its reset none.
    pub fn used(&self, now: f64) -> Option<f64> {
        if self.resets_at.is_some_and(|resets| resets <= now) {
            Some(0.)
        } else {
            self.percent
        }
    }

    /// Whether the window is used well ahead of its time passing (claude-swap's pace marker).
    pub fn ahead_of_pace(&self) -> bool {
        (self.percent.zip(self.pace)).is_some_and(|(used, pace)| used - pace >= AHEAD_THRESHOLD_PCT)
    }
}

/// What stands in the way of a reading, named with its remedy (`Problem::sentence`).
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// The usage endpoint said to wait until then (seconds since the epoch).
    RateLimited { until: f64 },
    /// The organisation doesn't allow OAuth sign-in: a lapsed plan.
    PlanLapsed,
    /// The TLS certificate was refused: a proxy that re-signs traffic, a portal, the clock.
    CertificateRefused,
    /// The stored login is dead: sign in again.
    SignInAgain,
    /// The access token expired; Claude Code renews it with its next message.
    TokenExpired,
    /// The Keychain was locked or busy: not signed out.
    KeychainUnavailable,
    /// The Mac's login belongs to another account than the one marked active.
    ForeignLogin,
    /// No network, or no answer in time.
    Offline,
    /// Anything else, as the accounts crate names it ("http-500", "bad-response").
    Other(String),
}

/// An account the person acts on: its slot, and its email for what's said of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub number: String,
    pub email: SharedString,
}

/// Whose login an account is: the panel groups the accounts by it, each group under its mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// Claude's: the logins the accounts crate keeps, and Claude Code's on the Mac.
    Anthropic,
    /// Google Antigravity's: manually switched profiles with passive quota readings.
    Google,
}

#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four facts of an account the panel draws apart: the Mac's login, in use, held out, \
              and kept"
)]
pub struct Row {
    /// The account's slot, as the accounts crate numbers them.
    pub number: String,
    pub provider: Provider,
    pub email: SharedString,
    pub organisation: Option<SharedString>,
    /// The plan's label ("Max 20x", "Pro"), when known.
    pub plan: Option<SharedString>,
    /// Whether it's the Mac's login now.
    pub active: bool,
    /// Whether it's the account in use, which every device's chats and terminals run as: for a
    /// Claude account, the pool's choice, or the Mac's login while the pool has none, as Claude's
    /// switcher decides it (`Switcher::set_choice`); for a Google profile, the active one.
    pub in_use: bool,
    /// Held out of auto-switch by the person; still one a click switches to.
    pub disabled: bool,
    /// Whether Koyo keeps its login, so a click can switch to it.
    pub switchable: bool,
    /// The 7 days first, then each model's.
    pub bars: Vec<Bar>,
    /// When the bars were measured, in seconds since the epoch; `None` with no reading yet.
    pub measured_at: Option<f64>,
    pub problem: Option<Problem>,
    /// A Claude account's identity, which the pool's records name it by; `None` for another
    /// provider's.
    pub key: Option<AccountKey>,
    /// What the pool says of it, when this device follows a pool that knows it.
    pub pool: Option<Pooled>,
}

/// What the pool says of a Claude account (`docs/hosts.md` 5.2, H15), the same on every device.
#[derive(Clone, Debug, PartialEq)]
pub struct Pooled {
    /// When its token for hosts was given, if it has one.
    pub token: Option<f64>,
    /// Whether Koyo keeps its login on this Mac. One it doesn't is the pool's alone: a click makes
    /// it the account in use, and its reading is the one another device recorded.
    pub kept: bool,
}

impl Row {
    pub fn slot(&self) -> Slot {
        Slot {
            number: self.number.clone(),
            email: self.email.clone(),
        }
    }

    /// The line under a Claude account's email: organisation, plan, whether it's the account
    /// in use or the Mac's login, whether it's held out of auto-switch, whether this Mac keeps
    /// it, and its token for hosts.
    pub fn under(&self) -> String {
        let in_use = self.pool.is_some() && self.in_use;
        let place = match (in_use, self.active) {
            (true, _) => Some("in use"),
            (false, true) => Some("the Mac's login"),
            (false, false) => None,
        };
        let token = super::words::token(self);
        let under = [
            self.organisation.as_deref(),
            self.plan.as_deref(),
            place,
            self.disabled.then_some("held out of auto-switch"),
            (!self.kept()).then_some("kept on another device"),
            token.as_deref(),
        ];
        under.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    /// Whether Koyo keeps its login on this Mac, so it can be switched to, held out or removed
    /// here.
    pub fn kept(&self) -> bool {
        self.pool.as_ref().is_none_or(|pool| pool.kept)
    }

    /// The primary window bar shown in the summary button and reset line (weekly first when present).
    pub fn primary_bar(&self) -> Option<&Bar> {
        self.bars.first()
    }
}

/// The 7-day bar's label.
pub const WEEKLY: &str = "7 days";
/// The 5-hour bar's label.
pub const FIVE_HOURS: &str = "5 hours";
/// Duration of a 5-hour rolling window in seconds.
pub const FIVE_HOURS_S: f64 = 5. * 3600.;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// Every account Koyo keeps, in its order.
    pub rows: Vec<Row>,
    /// The Mac's login when Koyo doesn't keep it yet: Add Current Login keeps it.
    pub unmanaged: Option<SharedString>,
    /// What's being done now, as "Switching to …".
    pub doing: Option<String>,
    /// What the last thing the person did said: why it failed, or what it warns of.
    pub said: Option<String>,
    /// Why the accounts couldn't be read.
    pub unreadable: Option<String>,
    /// A variable in the login shell that makes Claude Code ignore the login.
    pub overridden_by: Option<&'static str>,
    /// Auto-switch, while it's on.
    pub auto_switch: Option<AutoSwitch>,
}

/// One provider's accounts, as the panel draws them under its mark.
#[derive(Debug, PartialEq)]
pub struct Group<'a> {
    pub provider: Provider,
    /// Its accounts Koyo keeps, in their order.
    pub rows: Vec<&'a Row>,
    /// The Mac's login when Koyo doesn't keep it and it's this provider's: after the rows.
    pub unmanaged: Option<&'a SharedString>,
}

/// Auto-switch as the panel says it.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoSwitch {
    /// The usage, in percent, at which it moves on.
    pub threshold: f64,
    /// What it last did that matters, as said.
    pub said: Option<String>,
}

impl View {
    /// The active Claude account, if any.
    pub fn active(&self) -> Option<&Row> {
        self.active_for(Provider::Anthropic)
    }

    /// The Claude account in use, if any: the pool's, or with no pool the Mac's login.
    pub fn in_use(&self) -> Option<&Row> {
        self.in_use_for(Provider::Anthropic)
    }

    /// The account in use for `provider`, if any: Claude's is the pool's, or with no pool the
    /// Mac's login; another provider's is its active account.
    pub fn in_use_for(&self, provider: Provider) -> Option<&Row> {
        self.rows_for(provider).find(|row| row.in_use)
    }

    /// The active account for `provider`, if any.
    pub fn active_for(&self, provider: Provider) -> Option<&Row> {
        self.rows
            .iter()
            .find(|row| row.provider == provider && row.active)
    }

    /// Whether any account row belongs to `provider`.
    pub fn has_provider(&self, provider: Provider) -> bool {
        self.rows.iter().any(|row| row.provider == provider)
    }

    /// The rows belonging to `provider`, in order.
    pub fn rows_for(&self, provider: Provider) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(move |row| row.provider == provider)
    }

    /// The usage auto-switch moves on at, or would if it were on: what a window is coloured
    /// against.
    pub fn line(&self) -> f64 {
        (self.auto_switch.as_ref()).map_or(DEFAULT_THRESHOLD, |auto| auto.threshold)
    }

    /// The accounts by provider, the groups in the order their first account comes. The Mac's
    /// login Koyo doesn't keep is Claude Code's, so it's Anthropic's, last in that group.
    pub fn groups(&self) -> Vec<Group<'_>> {
        let unmanaged = (self.unmanaged.as_ref()).map(|email| (Provider::Anthropic, email));
        let providers = (self.rows.iter().map(|row| row.provider))
            .chain(unmanaged.map(|(provider, _)| provider));
        let mut groups: Vec<Group<'_>> = Vec::new();
        for provider in providers {
            if groups.iter().any(|group| group.provider == provider) {
                continue;
            }
            let rows = (self.rows.iter()).filter(|row| row.provider == provider);
            let login = unmanaged.filter(|(its, _)| *its == provider);
            groups.push(Group {
                provider,
                rows: rows.collect(),
                unmanaged: login.map(|(_, email)| email),
            });
        }
        groups
    }
}
