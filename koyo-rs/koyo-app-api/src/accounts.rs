//! The accounts as the person picks among them on a device of the pool, a phone: followed
//! ([`crate::rpc::FollowAccounts`]), and one made the one in use
//! ([`crate::rpc::Client::pick_account`]). Neither is an operation, so no agent has a tool of
//! them: agents read the accounts (`accounts_list`), and only the person switches.

use serde::{Deserialize, Serialize};

use crate::ops::accounts::{Account, AccountProvider};

/// What a pick is called in the activity log, and a stand-in is asked.
pub const PICK_ACCOUNT: &str = "account_pick";

/// An account the person may pick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickableAccount {
    /// What a pick names it by among its provider's.
    pub id: String,
    #[serde(flatten)]
    pub account: Account,
}

/// The accounts, Claude's first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PickableAccounts {
    pub accounts: Vec<PickableAccount>,
}

/// The account the person picks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountPick {
    pub provider: AccountProvider,
    pub id: String,
}
