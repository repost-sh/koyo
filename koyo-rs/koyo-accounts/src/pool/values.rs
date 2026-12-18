//! What the pool's records say of the accounts: an account's email, its token as its
//! [`ACCOUNT`] record says it, and its last reading as its [`USAGE`] record says it, each a JSON
//! object in the record's value, which holds 4 KiB at most: a token takes a few hundred bytes, a
//! reading about two hundred, and a hundred more for each limit of some models alone it says. The
//! account in use's record says the account's email, as its text.

use std::collections::BTreeSet;
use std::fmt;

use koyo_pool_api::kinds::{ACCOUNT, USAGE};
use koyo_pool_api::{KeyName, Kind};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// How long a token `claude setup-token` makes lasts: a year (Claude Code's documentation,
/// "Generate a long-lived token").
const TOKEN_LIFE_S: f64 = 365. * 86_400.;

/// The most bytes a token is: `claude setup-token`'s are about a hundred.
const TOKEN_MAX: usize = 512;

/// The prefix of Anthropic's OAuth access tokens, which `claude setup-token` prints (Claude
/// Code's `isAnthropicOAuthToken`).
const ACCESS_TOKEN_PREFIX: &str = "sk-ant-oat";

/// A Claude account as the pool knows it: the email the person gave as they added it, in lower
/// case, which names its records. Koyo can't learn the email from a token, nor the organisation:
/// one email is one account.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Email(KeyName);

/// Why what was typed isn't an account's email.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmailRefused {
    Empty,
    NotAnEmail,
}

impl fmt::Display for EmailRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EmailRefused::Empty => f.write_str("Type the account's email."),
            EmailRefused::NotAnEmail => f.write_str("That isn't an email."),
        }
    }
}

impl Email {
    /// What the person typed, trimmed and in lower case, as an account's email: `local@host.tld`,
    /// the local part of letters, digits and `._%+-`, the host of letters, digits, `.` and `-`,
    /// short enough to name a record.
    ///
    /// # Errors
    /// What was typed isn't one ([`EmailRefused`]).
    pub fn new(typed: &str) -> Result<Email, EmailRefused> {
        let email = typed.trim().to_lowercase();
        if email.is_empty() {
            return Err(EmailRefused::Empty);
        }
        let (local, domain) = email.split_once('@').ok_or(EmailRefused::NotAnEmail)?;
        let local_ok = !local.is_empty()
            && (local.chars()).all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c));
        let domain_ok = (domain.chars()).all(|c| c.is_ascii_alphanumeric() || ".-".contains(c));
        let (host, tld) = domain.rsplit_once('.').ok_or(EmailRefused::NotAnEmail)?;
        let tld_ok = tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic());
        if !local_ok || !domain_ok || host.is_empty() || !tld_ok {
            return Err(EmailRefused::NotAnEmail);
        }
        let name = KeyName::try_from(email).ok();
        name.map(Email).ok_or(EmailRefused::NotAnEmail)
    }

    /// The account a record's name, or the account in use's record's value, names: `None` for
    /// one [`Email::name`] didn't make.
    pub fn named(name: &str) -> Option<Email> {
        Email::new(name).ok().filter(|email| email.as_str() == name)
    }

    /// The name of its records.
    pub fn name(&self) -> KeyName {
        self.0.clone()
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Display for Email {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An account's token, as its [`ACCOUNT`] record says it: what `claude setup-token` printed
/// signed in as the account, which every process Koyo starts on any device runs Claude on while
/// the account is in use, and when the person gave it. Never logged: its `Debug` says only when
/// it was given.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupToken {
    token: String,
    /// When it was given, in seconds since the epoch.
    given_at: f64,
}

/// Why what was pasted isn't a token `claude setup-token` makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenRefused {
    Empty,
    /// It isn't an OAuth access token: an API key, a refresh token, or something else.
    NotAToken,
}

impl fmt::Display for TokenRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenRefused::Empty => f.write_str("Paste the token claude setup-token printed."),
            TokenRefused::NotAToken => f.write_str(
                "That isn't a token claude setup-token prints: those start with sk-ant-oat.",
            ),
        }
    }
}

impl SetupToken {
    /// What the person pasted, with every whitespace character in it dropped, as a token given
    /// at `given_at`. A token has none, while a paste may carry spaces, tabs and line breaks
    /// anywhere: those of a token wrapped over rows, or the blanks a row ends in.
    ///
    /// # Errors
    /// What was pasted isn't one ([`TokenRefused`]).
    pub fn new(pasted: &str, given_at: f64) -> Result<SetupToken, TokenRefused> {
        let token: String = pasted.chars().filter(|c| !c.is_whitespace()).collect();
        if token.is_empty() {
            return Err(TokenRefused::Empty);
        }
        let plain = token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !token.starts_with(ACCESS_TOKEN_PREFIX) || !plain || token.len() > TOKEN_MAX {
            return Err(TokenRefused::NotAToken);
        }
        Ok(SetupToken { token, given_at })
    }

    /// The token itself, for the environment of what a device starts.
    pub fn secret(&self) -> &str {
        &self.token
    }

    /// When it stops working: a year after it was given, which is when it was made at the
    /// latest.
    pub fn expires_at(&self) -> f64 {
        self.given_at + TOKEN_LIFE_S
    }
}

impl fmt::Debug for SetupToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetupToken")
            .field("given_at", &self.given_at)
            .finish_non_exhaustive()
    }
}

/// How far a window's use moves, in points, before a reading says more than the last one did.
const MOVED_POINTS: f64 = 1.;

/// How long a reading stands while its windows don't move: one heard this much later says more
/// than it though they haven't, so the reading shown is as of then.
const STANDS_S: f64 = 120.;

/// One window of an account's limits as a chat's reply said it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    /// The fraction used: 0–1, past 1 when use ran past the cap.
    pub utilization: f64,
    /// When the window resets, in seconds since the epoch.
    pub resets_at: f64,
}

/// A limit of an account's that only some models' use counts toward, as a chat's reply said it.
/// Claude names it by an id that says nothing of them: a reply names the model whose use counted
/// toward it, so its models are the ones the replies heard named.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    /// Claude's id of it.
    pub id: String,
    #[serde(flatten)]
    pub window: Window,
    /// The names of the models known to count toward it.
    pub models: BTreeSet<String>,
}

/// An account's last usage reading, as its [`USAGE`] record says it: the windows and the limits
/// of some models alone a chat's reply said, on the device the chat runs on, and when that device
/// heard them, by its clock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolUsage {
    /// When it was heard, in seconds since the epoch.
    pub measured_at: f64,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    /// The limits of some models alone, by id; none in a reading that said none.
    pub scopes: Vec<Scope>,
}

/// Whether a window moved from `was`, as an earlier reading said it, to `is`: it came or went,
/// its use moved by [`MOVED_POINTS`] or more, or its reset did.
fn moved(was: Option<Window>, is: Option<Window>) -> bool {
    match (was, is) {
        (Some(was), Some(is)) => {
            (is.utilization - was.utilization).abs() * 100. >= MOVED_POINTS
                || (is.resets_at - was.resets_at).abs() >= 1.
        }
        (None, None) => false,
        _ => true,
    }
}

impl PoolUsage {
    /// Its limit of some models alone of the id `id`, if it says one.
    fn scope(&self, id: &str) -> Option<&Scope> {
        self.scopes.iter().find(|scope| scope.id == id)
    }

    /// This reading, each of its limits of some models alone known of the models `last`, where
    /// there's one, knew of it too: a reply names only the model whose use counted, so a name is
    /// kept while its limit is, whichever device heard it.
    #[must_use]
    pub fn knowing(mut self, last: Option<&PoolUsage>) -> Self {
        for scope in &mut self.scopes {
            if let Some(was) = last.and_then(|last| last.scope(&scope.id)) {
                scope.models.extend(was.models.iter().cloned());
            }
        }
        self
    }

    /// Whether this reading, heard after `last`, says more than it: a window or a limit of some
    /// models alone [`moved`], or a model came to be known of such a limit; or it's [`STANDS_S`]
    /// later.
    pub fn says_more_than(&self, last: &PoolUsage) -> bool {
        let mut ids = (last.scopes.iter().chain(&self.scopes)).map(|scope| scope.id.as_str());
        let scope_moved = |id| {
            let (was, is) = (last.scope(id), self.scope(id));
            moved(was.map(|was| was.window), is.map(|is| is.window))
                || (is.zip(was)).is_some_and(|(is, was)| !is.models.is_subset(&was.models))
        };
        self.measured_at - last.measured_at >= STANDS_S
            || moved(last.five_hour, self.five_hour)
            || moved(last.seven_day, self.seven_day)
            || ids.any(scope_moved)
    }
}

/// A record's value as JSON.
fn encode(value: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(value).unwrap_or_default()
}

/// What a record's value says, `None` for one that isn't what Koyo writes, which is logged.
fn decode<T: DeserializeOwned>(what: &Kind, bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(bytes)
        .inspect_err(|error| log::warn!("a pool record of {what} doesn't read: {error}"))
        .ok()
}

impl SetupToken {
    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Option<SetupToken> {
        decode(&ACCOUNT, bytes)
    }
}

impl PoolUsage {
    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Option<PoolUsage> {
        decode(&USAGE, bytes)
    }
}
