//! What a device with a window does with the pool's accounts, on what its switcher keeps: the
//! accounts it records, the readings it records, the readings it takes in, and the switch of
//! its own login that follows the pool's choice.
//!
//! - It records each account its switcher keeps that the pool doesn't know; a record already
//!   there stays.
//! - It records each reading it measured later than the pool's of the account, so every
//!   device's panel says the same; and takes in each of the pool's readings later than its own
//!   (`Switcher::adopt_pool_readings`), which auto-switch then decides on. A reading taken in
//!   keeps the time it was measured, so it's never recorded back.
//! - A choice of another device's is followed: this device's own login switches to the account
//!   in use when the switcher keeps that account's login and it isn't the login already.

use std::collections::BTreeMap;

use koyo_gateway_wire::kinds::{ACCOUNT, ACCOUNT_IN_USE, ACCOUNT_IN_USE_NAME, CLAUDE_TOKEN, USAGE};
use koyo_gateway_wire::{Key, Kind};
use serde_json::Value;

use super::values::encode;
use super::{AccountKey, HostToken, PoolAccount, PoolUsage};
use crate::switcher::{AccountsSnapshot, Roster};
use crate::usage_store::UsageEntry;

/// The pool's accounts and servers' tokens as a device follows them, by their records' names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoolView {
    pub accounts: BTreeMap<String, PoolAccount>,
    pub usage: BTreeMap<String, PoolUsage>,
    /// The account in use, `None` while the pool says none.
    pub in_use: Option<AccountKey>,
    /// Each server's Claude tokens, by the server's device id, then by the account each is for.
    pub tokens: BTreeMap<String, BTreeMap<AccountKey, HostToken>>,
}

impl PoolView {
    /// Takes in what the record of `key` says now, `bytes`, or that nothing is said of it with
    /// `None`: removed, or gone with its device. A record of another kind, or one that doesn't
    /// read, says nothing.
    pub fn take(&mut self, key: &Key, bytes: Option<&[u8]>) {
        let name = key.name.as_str();
        if key.kind == ACCOUNT_IN_USE && key.name == ACCOUNT_IN_USE_NAME {
            self.in_use = bytes.and_then(AccountKey::decode);
        } else if key.kind == ACCOUNT {
            said(&mut self.accounts, name.to_owned(), bytes.and_then(PoolAccount::decode));
        } else if key.kind == USAGE {
            said(&mut self.usage, name.to_owned(), bytes.and_then(PoolUsage::decode));
        } else if key.kind == CLAUDE_TOKEN
            && let Some((server, account)) = token_of(name)
        {
            let held = self.tokens.entry(server.to_owned()).or_default();
            said(held, account, bytes.and_then(HostToken::decode));
            if held.is_empty() {
                self.tokens.remove(server);
            }
        }
    }
}

/// The name of the record of `server`'s token for `account`: `server/email/organizationUuid`,
/// the server by its device id, which has no `/`.
pub fn token_name(server: &str, account: &AccountKey) -> String {
    format!("{server}/{}", account.name())
}

/// The server and the account a token's record named `name` is of, `None` for a name
/// [`token_name`] didn't make.
fn token_of(name: &str) -> Option<(&str, AccountKey)> {
    let (server, account) = name.split_once('/')?;
    Some((server, AccountKey::from_name(account)?))
}

/// `name`'s entry of `records` is `value`, or there's none.
fn said<K: Ord, T>(records: &mut BTreeMap<K, T>, name: K, value: Option<T>) {
    match value {
        Some(value) => {
            records.insert(name, value);
        }
        None => {
            records.remove(&name);
        }
    }
}

/// A record a device writes: of `key`, saying `value`, or removed with `None`.
#[derive(Clone, PartialEq)]
pub struct Write {
    pub key: Key,
    pub value: Option<Vec<u8>>,
}

impl Write {
    /// The write of the record of `kind` named `name`, saying `value`; `None` when `name` can't
    /// name a record, which is logged.
    pub fn of(kind: Kind, name: &str, value: Option<Vec<u8>>) -> Option<Write> {
        match name.parse() {
            Ok(name) => Some(Write {
                key: Key { kind, name },
                value,
            }),
            Err(error) => {
                log::warn!("a record of {kind} can't be written of this account: {error}");
                None
            }
        }
    }

    /// The write that makes `key` the account in use.
    pub fn in_use(key: &AccountKey) -> Write {
        Write {
            key: Key {
                kind: ACCOUNT_IN_USE,
                name: ACCOUNT_IN_USE_NAME,
            },
            value: Some(key.encode()),
        }
    }
}

/// Its key alone: a value may hold a token.
impl std::fmt::Debug for Write {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.key)
    }
}

/// What a device records of `snapshot`, its switcher's accounts, that `pool` doesn't say yet:
/// each account it doesn't know, and each reading measured later than the pool's.
pub fn records_of(snapshot: &AccountsSnapshot, pool: &PoolView) -> Vec<Write> {
    let mut writes = Vec::new();
    for account in &snapshot.accounts {
        let identity = &account.slot.identity;
        let key = AccountKey::of(identity);
        let name = key.name();
        if !pool.accounts.contains_key(&name) {
            let recorded = PoolAccount {
                key,
                account_uuid: identity.uuid.clone(),
                organization_name: account.slot.organization_name.clone(),
            };
            writes.extend(Write::of(ACCOUNT, &name, Some(recorded.encode())));
        }
        writes.extend(reading_record(&name, &account.usage, pool));
    }
    writes
}

/// The record of `usage`, the switcher's entry of the account named `name`, when it holds a
/// reading measured later than the pool's.
pub fn reading_record(name: &str, usage: &UsageEntry, pool: &PoolView) -> Option<Write> {
    let (Some(Value::Object(reading)), Some(measured_at)) = (&usage.last_good, usage.fetched_at)
    else {
        return None;
    };
    let later = (pool.usage.get(name)).is_none_or(|known| measured_at > known.measured_at);
    let recorded = PoolUsage {
        measured_at,
        usage: reading.clone(),
    };
    later.then(|| Write::of(USAGE, name, Some(encode(&recorded))))?
}

/// The slot this device's login switches to, following the pool's choice `in_use`: the one
/// holding that account, when its login is kept and it isn't the login already.
pub fn to_follow(roster: &Roster, in_use: &AccountKey) -> Option<String> {
    let slot = (roster.slots.iter()).find(|slot| in_use.is(&slot.identity) && slot.has_backup)?;
    (roster.current.as_deref() != Some(slot.number.as_str())).then(|| slot.number.clone())
}
