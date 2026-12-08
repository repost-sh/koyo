//! Auto-switch on the pool's choice (H15): the engine's active account is the account in use the
//! pool says, which a device's own login follows only when it keeps that account's login, so
//! auto-switch watches the account the pool's chats and terminals run as. With no pool, or one
//! that says no account is in use yet, the account in use is the Mac's login, as without a
//! pool. Every other ask is the switcher's own: the readings it decides on are the store's,
//! which hold the pool's (`Switcher::adopt_pool_readings`), and a switch it makes is the
//! switcher's, which the app then writes as the pool's choice.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use super::AccountKey;
use crate::autoswitch::EngineHost;
use crate::oauth::RefreshOutcome;
use crate::switcher::{Roster, SlotIdentity, SwitchResult, Switcher};
use crate::usage_store::UsageEntry;
use crate::{Result, locked};

/// The pool's choice as the device last followed it: `None` with no pool, or none in use.
#[derive(Debug, Default)]
pub struct Choice(Mutex<Option<AccountKey>>);

impl Choice {
    pub fn set(&self, in_use: Option<AccountKey>) {
        *locked(&self.0) = in_use;
    }

    pub fn get(&self) -> Option<AccountKey> {
        locked(&self.0).clone()
    }
}

/// The engine's host: the switcher, with the pool's choice for its active account.
pub struct ChoiceHost {
    switcher: Arc<Switcher>,
    choice: Arc<Choice>,
}

impl ChoiceHost {
    pub fn new(switcher: Arc<Switcher>, choice: Arc<Choice>) -> ChoiceHost {
        ChoiceHost { switcher, choice }
    }
}

impl EngineHost for ChoiceHost {
    fn usage_entries_by_account(
        &self,
        fetch: &BTreeSet<String>,
        scheduled: bool,
    ) -> Result<BTreeMap<String, UsageEntry>> {
        EngineHost::usage_entries_by_account(&*self.switcher, fetch, scheduled)
    }

    /// The switcher's roster, its active slot the one holding the pool's choice: none when the
    /// switcher doesn't keep that account, whose device decides for it.
    fn roster(&self) -> Result<Roster> {
        let mut roster = self.switcher.roster()?;
        if let Some(choice) = self.choice.get() {
            roster.current = (roster.slots.iter())
                .find(|slot| choice.is(&slot.identity))
                .map(|slot| slot.number.clone());
        }
        Ok(roster)
    }

    fn backfill_account_uuid(&self, number: &str, slot: &SlotIdentity, uuid: &str) -> Result<()> {
        EngineHost::backfill_account_uuid(&*self.switcher, number, slot, uuid)
    }

    fn set_poll_threshold(&self, threshold: f64) {
        EngineHost::set_poll_threshold(&*self.switcher, threshold);
    }

    fn clear_poll_threshold(&self) {
        EngineHost::clear_poll_threshold(&*self.switcher);
    }

    fn read_account_credentials(&self, number: &str, email: &str) -> String {
        EngineHost::read_account_credentials(&*self.switcher, number, email)
    }

    fn consume_backup_grant(&self, number: &str, email: &str, snapshot: &str) -> RefreshOutcome {
        EngineHost::consume_backup_grant(&*self.switcher, number, email, snapshot)
    }

    fn switch_to(&self, number: &str) -> Result<SwitchResult> {
        EngineHost::switch_to(&*self.switcher, number)
    }
}
