//! Koyo's own, not in claude-swap: the pool's Claude accounts (`docs/hosts.md` 5.2, H15). The
//! devices of a pool share three kinds of record, kept by their gateways and merged as the pool
//! is (`koyo_gateway_wire::records`), the later of two writes of one key winning:
//!
//! - [`ACCOUNT`](koyo_gateway_wire::kinds::ACCOUNT), one per account Koyo knows, named by [`AccountKey::name`]: its email and
//!   organisation, and its token for hosts when the person gave one ([`PoolAccount`]). Every
//!   device with a window records the accounts its switcher keeps; the token lives in the record
//!   alone.
//! - [`USAGE`](koyo_gateway_wire::kinds::USAGE), one per account: its last usage reading, recorded by the device that read it
//!   from its own login, or heard it from a chat of the account in use ([`PoolUsage`]).
//! - [`ACCOUNT_IN_USE`](koyo_gateway_wire::kinds::ACCOUNT_IN_USE), one record: the account in use, which a switch by hand or by
//!   auto-switch on any device with a window writes.
//!
//! What each device does with them:
//!
//! - `values.rs`: what each record says, as JSON in its value.
//! - `daemons.rs`: what a terminal or a Claude Code started on the machine gets of the account
//!   in use, which the gateway's process decides for the daemons.
//! - `device.rs`: what a device with a window records of its accounts and readings, the pool's
//!   readings it takes in, and the switch of its own login that follows the pool's choice.
//!
//! Auto-switch decides on the pool's choice, which the switcher holds (`Switcher::set_choice`).

mod daemons;
mod device;
mod values;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::switcher::SlotIdentity;

pub use daemons::{machine_login, token_for_start};
pub use device::{PoolView, Write, live_reading, reading_record, records_of, to_follow};
pub use values::{HostToken, PoolAccount, PoolUsage, TOKEN_LIFE_S, TokenRefused};

/// An account as the pool knows it: the identity the switcher keys its slots by, an email and
/// an organisation's uuid (empty for a personal account), as cswap's `(email,
/// organizationUuid)`; one email may hold a personal and an organisation's account.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountKey {
    pub email: String,
    #[serde(default)]
    pub organization_uuid: String,
}

impl AccountKey {
    /// The account's records' name: `email/organizationUuid`. An email the switcher keeps has
    /// no `/` (`switcher::identity::validate_email`), so the name reads back as it was made.
    pub fn name(&self) -> String {
        format!("{}/{}", self.email, self.organization_uuid)
    }

    /// The key a record's name names, `None` for a name [`AccountKey::name`] didn't make.
    pub fn from_name(name: &str) -> Option<AccountKey> {
        let (email, organization_uuid) = name.split_once('/')?;
        (!email.is_empty()).then(|| AccountKey {
            email: email.to_owned(),
            organization_uuid: organization_uuid.to_owned(),
        })
    }

    /// The key of a slot's identity.
    pub fn of(identity: &SlotIdentity) -> AccountKey {
        AccountKey {
            email: identity.email.clone(),
            organization_uuid: identity.organization_uuid.clone(),
        }
    }

    /// Whether `identity` is this account, as the switcher finds a slot by its identity.
    pub fn is(&self, identity: &SlotIdentity) -> bool {
        self.email == identity.email && self.organization_uuid == identity.organization_uuid
    }
}
