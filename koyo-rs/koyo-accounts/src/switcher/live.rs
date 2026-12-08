//! Koyo's own addition, not in claude-swap: each chat reply's `rate_limit_event` updates the
//! active account's reading for free (`docs/claude-accounts.md` 4). The agent host passes the
//! windows Claude Code read from the response's headers ([`LiveLimits`]); they are made a
//! reading as cswap makes one from those headers (`oauth/headers.rs`).
//!
//! The reading is laid over the active slot's stored last good one, so a window the response
//! didn't carry keeps its stored value (a reply without the `7d_oi` bucket doesn't erase it,
//! and `spend` stays), and adopted as a reading of now, in one locked step of the usage store
//! (`UsageStore::adopt_over`): it never replaces a newer stored one, and leaves the fetch
//! state alone. No network and no credential read: the slot is the account in use's, the pool's
//! choice when there is one (`Switcher::set_choice`), else the live config's identity.

use crate::pool::AccountKey;
use crate::switcher::store::Data;
use crate::switcher::{LiveLimits, SlotIdentity, Switcher};
use crate::usage_store::UsageEntry;
use crate::{Result, locked};

impl Switcher {
    /// Holds the pool's choice of the account in use, which the roster, the snapshot and a
    /// chat's limits read: `None` with no pool, or one that names none, when the account in use
    /// is the Mac's login.
    pub fn set_choice(&self, choice: Option<AccountKey>) {
        *locked(&self.choice) = choice;
    }

    /// The account in use: the pool's choice, or with none the Mac's login, `live`.
    fn in_use(&self, live: Option<&SlotIdentity>) -> Option<AccountKey> {
        locked(&self.choice).clone().or_else(|| live.map(AccountKey::of))
    }

    /// The slot of `data` holding the account in use, the Mac's login being `live`; `None` when
    /// the switcher doesn't keep it.
    pub(crate) fn in_use_slot(&self, data: &Data, live: Option<&SlotIdentity>) -> Option<String> {
        let in_use = self.in_use(live)?;
        Switcher::find_account_slot(data, &in_use.email, &in_use.organization_uuid)
    }

    /// Takes a chat reply's rate-limit windows as the account in use's reading (the module
    /// says how). The slot's entry as adopted, for the app to redraw it, or `None` when nothing
    /// was: a reading with no window or an unusable one, an account in use the switcher doesn't
    /// keep, or a stored reading at least as new.
    ///
    /// # Errors
    /// As [`Switcher::get_sequence_data`], and the usage store's lock or write.
    pub fn adopt_live_limits(&self, limits: LiveLimits) -> Result<Option<UsageEntry>> {
        let Some(reading) = limits.reading(self.env.now()) else {
            return Ok(None);
        };
        let live = self.get_current_identity_triple();
        let Some(in_use) = self.in_use(live.as_ref()) else {
            return Ok(None);
        };
        let data = self.sequence_data_or_empty()?;
        let Some(num) =
            Switcher::find_account_slot(&data, &in_use.email, &in_use.organization_uuid)
        else {
            return Ok(None);
        };
        let inputs = self.poll_policy_inputs();
        self.usage_store.adopt_over(
            &num,
            &(in_use.email, in_use.organization_uuid),
            &reading,
            &inputs.model_names(),
        )
    }
}
