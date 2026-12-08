//! What a device with a window does with the pool's accounts, on what its switcher keeps: the
//! accounts it records, the readings it records, the readings it takes in, and the switch of
//! its own login that follows the pool's choice.
//!
//! - It records each account its switcher keeps that the pool doesn't know, with no token: a
//!   record already there may carry the token the person gave, and stays.
//! - It records each reading it measured later than the pool's of the account, so every
//!   device's panel says the same; and takes in each of the pool's readings later than its own
//!   (`Switcher::adopt_pool_readings`), which auto-switch then decides on. A reading taken in
//!   keeps the time it was measured, so it's never recorded back.
//! - A choice of another device's is followed: this device's own login switches to the account
//!   in use when the switcher keeps that account's login and it isn't the login already.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::values::encode;
use super::{ACCOUNT, AccountKey, IN_USE, IN_USE_NAME, PoolAccount, PoolUsage, USAGE};
use crate::oauth::LiveLimits;
use crate::switcher::{AccountsSnapshot, Roster};
use crate::usage_store::{UsageEntry, lay_over};

/// The pool's accounts as a device follows them, by their records' names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoolView {
    pub accounts: BTreeMap<String, PoolAccount>,
    pub usage: BTreeMap<String, PoolUsage>,
    /// The account in use, `None` while the pool says none.
    pub in_use: Option<AccountKey>,
}

impl PoolView {
    /// Takes in what the record of `kind` named `name` says now, `bytes`, or that nothing is said
    /// of it with `None`: removed, or gone with its device. A record of another kind, or one that
    /// doesn't read, says nothing.
    pub fn take(&mut self, kind: &str, name: &str, bytes: Option<&[u8]>) {
        match kind {
            IN_USE if name == IN_USE_NAME => self.in_use = bytes.and_then(AccountKey::decode),
            ACCOUNT => said(
                &mut self.accounts,
                name,
                bytes.and_then(PoolAccount::decode),
            ),
            USAGE => said(&mut self.usage, name, bytes.and_then(PoolUsage::decode)),
            _ => {}
        }
    }

    /// Forgets what the records of `kind` said, as a follower of them whose gateway went.
    pub fn forget(&mut self, kind: &str) {
        match kind {
            IN_USE => self.in_use = None,
            ACCOUNT => self.accounts.clear(),
            USAGE => self.usage.clear(),
            _ => {}
        }
    }
}

/// `name`'s entry of `records` is `value`, or there's none.
fn said<T>(records: &mut BTreeMap<String, T>, name: &str, value: Option<T>) {
    match value {
        Some(value) => {
            records.insert(name.to_owned(), value);
        }
        None => {
            records.remove(name);
        }
    }
}

/// A record a device writes: of `kind`, named `name`, saying `value`, or removed with `None`.
#[derive(Clone, PartialEq)]
pub struct Write {
    pub kind: &'static str,
    pub name: String,
    pub value: Option<Vec<u8>>,
}

impl std::fmt::Debug for Write {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.kind, self.name)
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
                token: None,
            };
            writes.push(Write {
                kind: ACCOUNT,
                name: name.clone(),
                value: Some(recorded.encode()),
            });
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
    (pool.usage.get(name))
        .is_none_or(|known| measured_at > known.measured_at)
        .then(|| Write {
            kind: USAGE,
            name: name.to_owned(),
            value: Some(encode(&PoolUsage {
                measured_at,
                usage: reading.clone(),
            })),
        })
}

/// The slot this device's login switches to, following the pool's choice `in_use`: the one
/// holding that account, when its login is kept and it isn't the login already.
pub fn to_follow(roster: &Roster, in_use: &AccountKey) -> Option<String> {
    let slot = (roster.slots.iter()).find(|slot| in_use.is(&slot.identity) && slot.has_backup)?;
    (roster.current.as_deref() != Some(slot.number.as_str())).then(|| slot.number.clone())
}

/// A chat's limits, heard at `now` from a chat of the account in use on any device, as that
/// account's reading: laid over the pool's last reading of it, `over`, so a window the reply
/// didn't carry keeps its value, as the switcher lays one over its own. `None` when the reply
/// carried nothing usable.
pub fn live_reading(limits: &LiveLimits, over: Option<&PoolUsage>, now: f64) -> Option<PoolUsage> {
    let reading = limits.reading(now)?;
    let stored = over.map(|known| Value::Object(known.usage.clone()));
    let usage = match lay_over(stored.as_ref(), &reading) {
        Value::Object(usage) => usage,
        _ => Map::new(),
    };
    Some(PoolUsage {
        measured_at: now,
        usage,
    })
}
