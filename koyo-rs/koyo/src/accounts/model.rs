//! What the button and the panel show of the accounts: the pool's Claude accounts with each
//! one's last reading, and the Google profiles. Countdowns and a window past its reset are worked
//! out when drawn, never stored: a Claude window past its reset is empty with no reset, as it
//! starts again only at the next message.

use gpui_kit::SharedString;
use koyo_accounts::pool::Email;

/// One window's bar: a weekly or 5-hour rolling window, or a limit of some models alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    /// "7 days", "5 hours", or for a limit of some models alone, the models known to count
    /// toward it ("Fable 5.2"), or [`MODEL_LIMIT`] while none is.
    pub label: SharedString,
    /// Percent used; `None` for an unknown, shown as "?", never 0 %.
    pub percent: Option<f64>,
    /// When the window resets, in seconds since the epoch.
    pub resets_at: Option<f64>,
    /// How long the window runs before it starts again on its own, in seconds, for one that
    /// does (Google's quota windows); `None` for one that starts at the next message (Claude's),
    /// whose next reset no one knows once its last has passed.
    pub rolls_every: Option<f64>,
}

impl Bar {
    /// The bar as of `now`: a window whose reset has passed is empty; one that rolls has
    /// started again and resets a whole number of periods later (claude-swap 1d38e67), and one
    /// that starts at the next message has no reset until a reply says one.
    pub fn as_of(&self, now: f64) -> Bar {
        match self.resets_at {
            Some(resets) if resets <= now => Bar {
                percent: Some(0.),
                resets_at: (self.rolls_every)
                    .map(|period| resets + (((now - resets) / period).floor() + 1.) * period),
                ..self.clone()
            },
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
}

/// Whose login an account is: the panel groups the accounts by it, each group under its mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// Claude's: the pool's accounts, each with its token.
    Anthropic,
    /// Google Antigravity's: manually switched profiles with passive quota readings.
    Google,
    /// Grok (`SpaceXSI`): local CLI login with plan credit usage readings.
    Grok,
}

impl Provider {
    /// Account providers in display order.
    pub const ALL: [Self; 3] = [Self::Anthropic, Self::Google, Self::Grok];

    /// Percent threshold above which this provider's gauge turns red.
    pub fn warning_line(self) -> f64 {
        match self {
            Self::Anthropic | Self::Grok => LINE,
            Self::Google => GOOGLE_LINE,
        }
    }

    /// Human-readable provider name for tooltips and fallbacks.
    pub fn label(self) -> &'static str {
        match self {
            Self::Anthropic => "Claude",
            Self::Google => "Google",
            Self::Grok => crate::providers::display_name(crate::providers::GROK),
        }
    }
}

/// How near its warning threshold a usage window stands, ordered by urgency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UsageLevel {
    Unknown,
    Calm,
    Near,
    Over,
}

impl UsageLevel {
    /// Classifies `used` percent against `line`.
    pub fn of(used: Option<f64>, line: f64) -> Self {
        match used {
            None => Self::Unknown,
            Some(pct) if pct >= line => Self::Over,
            Some(pct) if pct >= line - NEAR_LINE => Self::Near,
            Some(_) => Self::Calm,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// What tells the row apart: a Claude account's email, a Google profile's id.
    pub number: String,
    pub provider: Provider,
    pub email: SharedString,
    /// A Google profile's plan ("Google AI Pro"), when known.
    pub plan: Option<SharedString>,
    /// Whether it's the account in use: for a Claude account, the pool's, which every device's
    /// chats and terminals run as; for a Google profile, the active one.
    pub in_use: bool,
    /// The 7 days first, then the 5 hours when reported, then each limit of some models alone.
    pub bars: Vec<Bar>,
    /// When the bars were measured, in seconds since the epoch; `None` with no reading yet.
    pub measured_at: Option<f64>,
    /// A Claude account, which the pool's records name it by; `None` for a Google profile.
    pub key: Option<Email>,
    /// When a Claude account's token runs out, in seconds since the epoch.
    pub expires_at: Option<f64>,
}

impl Row {
    /// The primary window bar shown in the summary button and reset line (weekly first when present).
    pub fn primary_bar(&self) -> Option<&Bar> {
        self.bars.first()
    }
}

/// The 7-day bar's label.
pub const WEEKLY: &str = "7 days";
/// The 5-hour bar's label.
pub const FIVE_HOURS: &str = "5 hours";
/// A limit of some models alone's label while no model is known to count toward it.
pub const MODEL_LIMIT: &str = "Model limit";
/// Duration of a 5-hour rolling window in seconds.
pub const FIVE_HOURS_S: f64 = 5. * 3600.;
/// Duration of a weekly rolling window in seconds.
pub const WEEKLY_PERIOD_S: f64 = 7. * 86_400.;

/// What a window is coloured against: red at it, amber nearing it.
pub const LINE: f64 = 90.;
/// Usage above which a Google quota gauge turns red.
pub const GOOGLE_LINE: f64 = 95.;
/// How far under its line a window turns amber.
pub const NEAR_LINE: f64 = 15.;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// The Claude accounts, by email, then the Google profiles in their order.
    pub rows: Vec<Row>,
}

/// One provider's accounts, as the panel draws them under its mark.
#[derive(Debug, PartialEq)]
pub struct Group<'a> {
    pub provider: Provider,
    /// Its accounts, in their order.
    pub rows: Vec<&'a Row>,
}

impl View {
    /// The account in use for `provider`, if any: Claude's is the pool's; a Google profile, the
    /// active one.
    pub fn in_use_for(&self, provider: Provider) -> Option<&Row> {
        self.rows_for(provider).find(|row| row.in_use)
    }

    /// The rows belonging to `provider`, in order.
    pub fn rows_for(&self, provider: Provider) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(move |row| row.provider == provider)
    }

    /// The accounts by provider, the groups in the order their first account comes.
    pub fn groups(&self) -> Vec<Group<'_>> {
        let mut groups: Vec<Group<'_>> = Vec::new();
        for row in &self.rows {
            match groups.iter_mut().find(|group| group.provider == row.provider) {
                Some(group) => group.rows.push(row),
                None => groups.push(Group {
                    provider: row.provider,
                    rows: vec![row],
                }),
            }
        }
        groups
    }
}
