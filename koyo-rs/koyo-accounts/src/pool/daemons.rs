//! The account in use as the machine's daemons read it (`docs/hosts.md` 5.2, Tokens). The
//! gateway's process follows the pool's [`super::IN_USE`] and [`super::ACCOUNT`] records and
//! keeps [`IN_USE_FILE`] in its folder current, readable by its user alone: the account in use
//! and its token for hosts, or no file while the pool says no account is in use or the gateway
//! isn't running. The terminal daemon and the agent host read it whenever they start a process
//! (a terminal; a Claude Code or its SDK's process), each a file read where a request to the
//! gateway would be a connection, a hello and a page for every terminal, and the agent host
//! speaks none of the gateway's protocol: as the agent host reads `machine.json`.
//!
//! Where the machine's own Claude login is the account in use ([`machine_login`], the
//! `oauthAccount` of its global config, as the switcher reads the live login), a process gets
//! nothing, so the login serves: a token would take its place and can't do all a login does.
//! Anywhere else it gets `CLAUDE_CODE_OAUTH_TOKEN`, the account's token; with no token for the
//! account, nothing, and Claude Code says what it says signed out.

use std::fmt;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{AccountKey, PoolAccount};
use crate::Vars;
use crate::credentials::parse_oauth_account;
use crate::oauth::value::str_at;
use crate::paths::global_config_in;

/// The file the gateway's process keeps in its folder.
pub const IN_USE_FILE: &str = "claude-account.json";

/// What [`IN_USE_FILE`] says: the account in use and its token for hosts, if it has one. Its
/// `Debug` never shows the token.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InUseFile {
    #[serde(flatten)]
    pub key: AccountKey,
    #[serde(default)]
    pub account_uuid: String,
    #[serde(default)]
    pub token: Option<String>,
}

impl InUseFile {
    /// The account in use, `choice`, with what its record says, `account`, if there's one.
    pub fn of(choice: &AccountKey, account: Option<&PoolAccount>) -> InUseFile {
        InUseFile {
            key: choice.clone(),
            account_uuid: account
                .map(|account| account.account_uuid.clone())
                .unwrap_or_default(),
            token: (account.and_then(|account| account.token.as_ref()))
                .map(|token| token.secret().to_owned()),
        }
    }
}

impl fmt::Debug for InUseFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InUseFile")
            .field("key", &self.key)
            .field("account_uuid", &self.account_uuid)
            .field("token", &self.token.as_ref().map(|_| "…"))
            .finish()
    }
}

/// What the file at `path` says; `None` with no file there, or one that doesn't read, which is
/// logged.
pub fn read_in_use(path: &Path) -> Option<InUseFile> {
    let text = match std::fs::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            log::warn!(
                "the account in use at {} can't be read: {error}",
                path.display()
            );
            return None;
        }
    };
    serde_json::from_slice(&text)
        .inspect_err(|error| {
            log::warn!(
                "the account in use at {} doesn't read: {error}",
                path.display()
            );
        })
        .ok()
}

/// The machine's own Claude login, the `oauthAccount` of the global config Claude Code reads
/// in `home` under `vars` (`paths::global_config_in`); `None` with none.
pub fn machine_login(home: &Path, vars: &Vars) -> Option<AccountKey> {
    let oauth = parse_oauth_account(&global_config_in(home, vars))?;
    let email = str_at(&oauth, "emailAddress").filter(|email| !email.is_empty())?;
    Some(AccountKey {
        email: email.to_owned(),
        organization_uuid: str_at(&oauth, "organizationUuid")
            .unwrap_or_default()
            .to_owned(),
    })
}

/// The `CLAUDE_CODE_OAUTH_TOKEN` a process started now gets: the account in use's token, unless
/// the machine's `login` is that account; none with no account in use or no token for it.
pub fn token_for_start<'a>(
    in_use: Option<&'a InUseFile>,
    login: Option<&AccountKey>,
) -> Option<&'a str> {
    let in_use = in_use?;
    if login == Some(&in_use.key) {
        return None;
    }
    in_use.token.as_deref()
}
