//! The accounts, as agents read them and as the person picks among them.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use crate::accounts::{AccountPick, PickableAccount, PickableAccounts};
use crate::convert::{all, enumerated, enumeration, given, read_all};
use crate::ops::accounts::{Account, AccountProvider, AccountWindow, AccountsListOutput};

impl From<AccountWindow> for pb::UsageWindow {
    fn from(value: AccountWindow) -> Self {
        pb::UsageWindow {
            name: value.name,
            percent: value.percent,
            resets_at_ms: value.resets_at.unwrap_or_default(),
        }
    }
}

impl From<pb::UsageWindow> for AccountWindow {
    fn from(value: pb::UsageWindow) -> Self {
        AccountWindow {
            name: value.name,
            percent: value.percent,
            resets_at: given(value.resets_at_ms),
        }
    }
}

enumeration!(AccountProvider {
    Claude,
    Antigravity,
    Grok,
});

impl From<Account> for pb::Account {
    fn from(value: Account) -> Self {
        pb::Account {
            provider: i32::from(pb::AccountProvider::from(value.provider)),
            name: value.name,
            in_use: value.in_use,
            plan: value.plan.unwrap_or_default(),
            token_expires_at_ms: value.token_expires_at.unwrap_or_default(),
            windows: all(value.windows),
            read_at_ms: value.read_at.unwrap_or_default(),
        }
    }
}

impl TryFrom<pb::Account> for Account {
    type Error = Invalid;

    fn try_from(value: pb::Account) -> Result<Self, Invalid> {
        Ok(Account {
            provider: enumerated::<pb::AccountProvider, _>(value.provider, "a provider")?,
            name: value.name,
            in_use: value.in_use,
            plan: given(value.plan),
            token_expires_at: given(value.token_expires_at_ms),
            windows: all(value.windows),
            read_at: given(value.read_at_ms),
        })
    }
}

impl From<AccountsListOutput> for pb::ListAccountsResponse {
    fn from(value: AccountsListOutput) -> Self {
        pb::ListAccountsResponse {
            accounts: all(value.accounts),
        }
    }
}

impl TryFrom<pb::ListAccountsResponse> for AccountsListOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListAccountsResponse) -> Result<Self, Invalid> {
        Ok(AccountsListOutput {
            accounts: read_all(value.accounts)?,
        })
    }
}

impl From<PickableAccount> for pb::PickableAccount {
    fn from(value: PickableAccount) -> Self {
        pb::PickableAccount {
            id: value.id,
            account: Some(value.account.into()),
        }
    }
}

impl TryFrom<pb::PickableAccount> for PickableAccount {
    type Error = Invalid;

    fn try_from(value: pb::PickableAccount) -> Result<Self, Invalid> {
        Ok(PickableAccount {
            id: value.id,
            account: required(value.account, "an account")?.try_into()?,
        })
    }
}

impl From<PickableAccounts> for pb::FollowAccountsResponse {
    fn from(value: PickableAccounts) -> Self {
        pb::FollowAccountsResponse {
            accounts: all(value.accounts),
        }
    }
}

impl TryFrom<pb::FollowAccountsResponse> for PickableAccounts {
    type Error = Invalid;

    fn try_from(value: pb::FollowAccountsResponse) -> Result<Self, Invalid> {
        Ok(PickableAccounts {
            accounts: read_all(value.accounts)?,
        })
    }
}

impl From<AccountPick> for pb::PickAccountRequest {
    fn from(value: AccountPick) -> Self {
        pb::PickAccountRequest {
            provider: i32::from(pb::AccountProvider::from(value.provider)),
            id: value.id,
        }
    }
}

impl TryFrom<pb::PickAccountRequest> for AccountPick {
    type Error = Invalid;

    fn try_from(value: pb::PickAccountRequest) -> Result<Self, Invalid> {
        Ok(AccountPick {
            provider: enumerated::<pb::AccountProvider, _>(value.provider, "a provider")?,
            id: value.id,
        })
    }
}
