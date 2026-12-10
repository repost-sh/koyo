//! The pool's accounts as a device follows them, and the records a window writes of them.

use std::collections::BTreeMap;

use koyo_gateway_wire::kinds::{ACCOUNT, ACCOUNT_IN_USE, ACCOUNT_IN_USE_NAME, USAGE};
use koyo_gateway_wire::{Key, Kind};

use super::{Email, PoolUsage, SetupToken};

/// The pool's accounts as a device follows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoolView {
    /// Each account, with its token.
    pub accounts: BTreeMap<Email, SetupToken>,
    /// Each account's last reading.
    pub usage: BTreeMap<Email, PoolUsage>,
    /// The account in use, `None` while the pool says none.
    pub in_use: Option<Email>,
}

impl PoolView {
    /// Takes in what the record of `key` says now, `bytes`, or that nothing is said of it with
    /// `None`: removed, or gone with its device. A record of another kind, or one that doesn't
    /// read, says nothing.
    pub fn take(&mut self, key: &Key, bytes: Option<&[u8]>) {
        if key.kind == ACCOUNT_IN_USE && key.name == ACCOUNT_IN_USE_NAME {
            self.in_use = bytes
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .and_then(Email::named);
            return;
        }
        let Some(email) = Email::named(key.name.as_str()) else {
            return;
        };
        if key.kind == ACCOUNT {
            said(&mut self.accounts, email, bytes.and_then(SetupToken::decode));
        } else if key.kind == USAGE {
            said(&mut self.usage, email, bytes.and_then(PoolUsage::decode));
        }
    }

    /// The account a process started now runs as, with its token: the account in use, while the
    /// pool has it; none while the pool names none or doesn't have the one it names.
    pub fn given(&self) -> Option<(&Email, &SetupToken)> {
        self.accounts.get_key_value(self.in_use.as_ref()?)
    }
}

/// `email`'s entry of `records` is `value`, or there's none.
fn said<T>(records: &mut BTreeMap<Email, T>, email: Email, value: Option<T>) {
    match value {
        Some(value) => {
            records.insert(email, value);
        }
        None => {
            records.remove(&email);
        }
    }
}

/// A record a window writes: of `key`, saying `value`, or removed with `None`.
#[derive(Clone, PartialEq)]
pub struct Write {
    pub key: Key,
    pub value: Option<Vec<u8>>,
}

impl Write {
    /// The write of the record of `kind` of `email`, saying `value`.
    fn of(kind: Kind, email: &Email, value: Option<Vec<u8>>) -> Write {
        Write {
            key: Key {
                kind,
                name: email.name(),
            },
            value,
        }
    }

    /// The write that keeps `email`'s account with `token`, or with `None` removes it.
    pub fn account(email: &Email, token: Option<&SetupToken>) -> Write {
        Write::of(ACCOUNT, email, token.map(SetupToken::encode))
    }

    /// The write that keeps `usage` as `email`'s last reading, or with `None` removes it.
    pub fn usage(email: &Email, usage: Option<&PoolUsage>) -> Write {
        Write::of(USAGE, email, usage.map(PoolUsage::encode))
    }

    /// The write that makes `email` the account in use, or with `None` names none.
    pub fn in_use(email: Option<&Email>) -> Write {
        Write {
            key: Key {
                kind: ACCOUNT_IN_USE,
                name: ACCOUNT_IN_USE_NAME,
            },
            value: email.map(|email| email.as_str().as_bytes().to_vec()),
        }
    }
}

/// Its key alone: a value may hold a token.
impl std::fmt::Debug for Write {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.key)
    }
}
