//! The accounts (`docs/claude-accounts.md` 6, `docs/app-control.md` 5) as Koyo shows them,
//! Claude's and Google Antigravity's: which of each is in use, and how much of its windows is
//! used. Listing them is a read; switching stays with the person.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::shared::{NoInput, count};
use crate::{Hints, Operation, Scope};

/// One window of an account's usage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountWindow {
    /// "7 days", "5 hours", or for a limit of some models alone, the models known to count toward
    /// it ("Fable 5.2"), or "Model limit" while none is.
    pub name: String,
    /// Percent used, or null when the reading didn't say.
    pub percent: Option<f64>,
    /// When it resets, in milliseconds since the Unix epoch; for a Claude window, none once its
    /// reset has passed, as it starts again only at the next message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
}

/// Whose an account is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccountProvider {
    Claude,
    /// Google Antigravity, which Gemini models run on.
    Antigravity,
    /// Grok (`SpaceXSI`).
    Grok,
}

/// One account Koyo shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub provider: AccountProvider,
    /// Its email, or its profile's label when that's not known.
    pub name: String,
    /// Whether it's the one its provider's chats run as.
    pub in_use: bool,
    /// Its subscription, where its provider says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// An estimate of when its token runs out, in milliseconds since the Unix epoch: a year after
    /// it was added, as Koyo can't read a token's real expiry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_expires_at: Option<u64>,
    /// Its usage as last read: the 7 days first, then the 5 hours, then each limit of some models
    /// alone; none until it's read.
    pub windows: Vec<AccountWindow>,
    /// When its usage was last read, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<u64>,
}

/// The accounts `accounts_list` found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountsListOutput {
    /// The accounts, Claude's first.
    pub accounts: Vec<Account>,
}

/// `accounts_list`: the accounts and their usage.
#[derive(Debug)]
pub struct AccountsList;

impl Operation for AccountsList {
    const NAME: &'static str = "accounts_list";
    const TITLE: &'static str = "List accounts";
    const SCOPE: Scope = Scope::Read;
    const DESCRIPTION: &'static str = "The Claude, Google Antigravity (Gemini), and SpaceXSI (Grok) accounts Koyo runs chats as: which is in use, and how much of each one's usage windows is used, in percent, with when each resets. Switching accounts is the person's.";
    const HINTS: Hints = Hints::READ;
    type Input = NoInput;
    type Output = AccountsListOutput;

    fn summary(output: &AccountsListOutput) -> String {
        let listed = count(output.accounts.len(), "account", "accounts");
        let in_use: Vec<&str> = (output.accounts.iter())
            .filter(|account| account.in_use)
            .map(|account| account.name.as_str())
            .collect();
        if in_use.is_empty() {
            listed
        } else {
            format!("{listed}, in use: {}", in_use.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_account_carries_only_what_it_knows() {
        let output = AccountsListOutput {
            accounts: vec![Account {
                provider: AccountProvider::Claude,
                name: "ana@example.com".into(),
                in_use: true,
                plan: None,
                token_expires_at: Some(1_830_000_000_000),
                windows: vec![AccountWindow {
                    name: "7 days".into(),
                    percent: None,
                    resets_at: Some(1_800_000_000_000),
                }],
                read_at: None,
            }],
        };
        assert_eq!(
            serde_json::to_value(&output).unwrap(),
            json!({
                "accounts": [{
                    "provider": "claude", "name": "ana@example.com", "inUse": true,
                    "tokenExpiresAt": 1_830_000_000_000_u64,
                    "windows": [{ "name": "7 days", "percent": null, "resetsAt": 1_800_000_000_000_u64 }],
                }]
            })
        );
        assert_eq!(
            AccountsList::summary(&output),
            "1 account, in use: ana@example.com"
        );
    }
}
