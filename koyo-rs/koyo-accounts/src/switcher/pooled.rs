//! Koyo's own addition, not in claude-swap: the pool's readings of the accounts this switcher
//! keeps, taken into its usage store (`pool`), so the panel and auto-switch read what any device
//! of the pool measured last. Each is kept at the time it was measured
//! (`UsageStore::adopt_measured`): one older than the store's is left, and one taken in is no
//! newer than the pool's, so it isn't recorded back.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::Result;
use crate::pool::{AccountKey, PoolUsage};
use crate::switcher::Switcher;
use crate::usage_store::Identities;

impl Switcher {
    /// Takes in `readings`, the pool's by account name, for the slots holding those accounts:
    /// the slots whose reading was replaced.
    ///
    /// # Errors
    /// As [`Switcher::roster`], and the usage store's lock or write.
    pub fn adopt_pool_readings(
        &self,
        readings: &BTreeMap<String, PoolUsage>,
    ) -> Result<BTreeSet<String>> {
        let roster = self.roster()?;
        let mut taken = BTreeMap::new();
        let mut identities = Identities::new();
        for slot in &roster.slots {
            let Some(reading) = readings.get(&AccountKey::of(&slot.identity).name()) else {
                continue;
            };
            let usage = Value::Object(reading.usage.clone());
            taken.insert(slot.number.clone(), (usage, reading.measured_at));
            identities.insert(
                slot.number.clone(),
                (
                    slot.identity.email.clone(),
                    slot.identity.organization_uuid.clone(),
                ),
            );
        }
        self.usage_store.adopt_measured(&taken, &identities)
    }
}
