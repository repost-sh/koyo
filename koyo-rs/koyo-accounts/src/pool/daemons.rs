//! What a Claude Code or a terminal started on the machine gets of the pool's account in use
//! (`docs/hosts.md` 5.2, Tokens), which the gateway's process decides for the machine's daemons
//! as the pool's records or the machine's own login change, and writes for them to merge into
//! what they start (`koyo_gateway_control::start`).
//!
//! Where the machine's own Claude login is the account in use ([`machine_login`], the
//! `oauthAccount` of its global config, as the switcher reads the live login), a process gets
//! nothing, so the login serves: a token would take its place and can't do all a login does.
//! Anywhere else it gets the account's token; with no token for the account, nothing, and Claude
//! Code says what it says signed out.

use std::path::Path;

use super::{AccountKey, PoolView};
use crate::Vars;
use crate::credentials::parse_oauth_account;
use crate::oauth::value::str_at;
use crate::paths::global_config_in;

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

/// The token a process started now gets, as the pool `pool` says: the account in use's, unless
/// the machine's `login` is that account; none with no account in use or no token for it.
pub fn token_for_start<'a>(pool: &'a PoolView, login: Option<&AccountKey>) -> Option<&'a str> {
    let in_use = pool.in_use.as_ref()?;
    if login == Some(in_use) {
        return None;
    }
    let account = pool.accounts.get(&in_use.name())?;
    account.token.as_ref().map(super::HostToken::secret)
}
