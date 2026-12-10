//! Accounts' settings: whether Koyo tracks Google Antigravity's quota through `agy`'s
//! `statusLine` hook. The Claude accounts are the pool's, kept with no setting of their own.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AccountSettings {
    /// Whether Koyo configures `agy`'s official `statusLine` hook to passively track Google quota.
    pub track_google_quota: bool,
}

impl Default for AccountSettings {
    fn default() -> Self {
        AccountSettings {
            track_google_quota: true,
        }
    }
}
