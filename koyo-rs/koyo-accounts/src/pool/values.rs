//! What the pool's records say of the accounts and the servers' Claude tokens, each a JSON object
//! in the record's value, which holds 4 KiB at most: an account or a token takes a few hundred
//! bytes, a reading about a kilobyte.

use std::fmt;

use koyo_gateway_wire::Kind;
use koyo_gateway_wire::kinds::{ACCOUNT, ACCOUNT_IN_USE, CLAUDE_TOKEN, USAGE};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::AccountKey;

/// How long a token `claude setup-token` makes lasts: a year (Claude Code's documentation,
/// "Generate a long-lived token").
pub const TOKEN_LIFE_S: f64 = 365. * 86_400.;

/// The most bytes a token is: `claude setup-token`'s are about a hundred.
const TOKEN_MAX: usize = 512;

/// The prefix of Anthropic's OAuth access tokens, which `claude setup-token` prints
/// (`credentials::shared`'s `OAUTH_TOKEN_PREFIXES`, Claude Code's `isAnthropicOAuthToken`).
const ACCESS_TOKEN_PREFIX: &str = "sk-ant-oat";

/// An account Koyo knows, as its [`ACCOUNT`] record says it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolAccount {
    #[serde(flatten)]
    pub key: AccountKey,
    /// Claude's `accountUuid` for it, when the device that recorded it knew one.
    #[serde(default)]
    pub account_uuid: String,
    /// Its organisation's name, `""` for a personal account.
    #[serde(default)]
    pub organization_name: String,
}

/// A server's Claude token, as its [`CLAUDE_TOKEN`] record says it: what `claude setup-token`
/// printed, and when the person gave it to the server. Never logged: its `Debug` says only when
/// it was given.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostToken {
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

impl HostToken {
    /// What the person pasted, trimmed, as a token given at `given_at`.
    ///
    /// # Errors
    /// What was pasted isn't one ([`TokenRefused`]).
    pub fn new(pasted: &str, given_at: f64) -> Result<HostToken, TokenRefused> {
        let token = pasted.trim();
        if token.is_empty() {
            return Err(TokenRefused::Empty);
        }
        let plain = token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !token.starts_with(ACCESS_TOKEN_PREFIX) || !plain || token.len() > TOKEN_MAX {
            return Err(TokenRefused::NotAToken);
        }
        Ok(HostToken {
            token: token.to_owned(),
            given_at,
        })
    }

    /// The token itself, for the environment of what the server starts alone.
    pub fn secret(&self) -> &str {
        &self.token
    }

    pub fn given_at(&self) -> f64 {
        self.given_at
    }

    /// When it stops working: a year after it was given, which is when it was made at the
    /// latest.
    pub fn expires_at(&self) -> f64 {
        self.given_at + TOKEN_LIFE_S
    }
}

impl fmt::Debug for HostToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostToken")
            .field("given_at", &self.given_at)
            .finish_non_exhaustive()
    }
}

/// An account's last usage reading, as its [`USAGE`] record says it: the reading in the
/// switcher's shape (`oauth::build_usage_result`'s), and when the device that recorded it
/// measured it, by its clock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolUsage {
    pub measured_at: f64,
    pub usage: Map<String, Value>,
}

/// A record's value as JSON.
pub(super) fn encode(value: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(value).unwrap_or_default()
}

/// What a record's value says, `None` for one that isn't what Koyo writes, which is logged.
pub(super) fn decode<T: DeserializeOwned>(what: &Kind, bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(bytes)
        .inspect_err(|error| log::warn!("a pool record of {what} doesn't read: {error}"))
        .ok()
}

impl PoolAccount {
    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Option<PoolAccount> {
        decode(&ACCOUNT, bytes)
    }
}

impl HostToken {
    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Option<HostToken> {
        decode(&CLAUDE_TOKEN, bytes)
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

impl AccountKey {
    /// The account in use's record's value.
    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Option<AccountKey> {
        decode(&ACCOUNT_IN_USE, bytes)
    }
}
