//! Claude accounts (`docs/claude-accounts.md` 6, `docs/app-control.md` 5): the pool's Claude
//! accounts as Koyo shows them, the account in use among them, and how much of each one's
//! windows is used. Listing them is a read; switching stays with the person.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::shared::{NoInput, count};
use crate::{Hints, Operation, Reach, Scope};

/// One window of an account's usage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountWindow {
    /// "7 days", "5 hours", or the model whose own weekly limit it is ("Fable").
    pub name: String,
    /// Percent used, or null when the reading didn't say.
    pub percent: Option<f64>,
    /// When it resets, in milliseconds since the Unix epoch; for a Claude window, none once its
    /// reset has passed, as it starts again only at the next message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// Whether it's used faster than its time passes.
    pub ahead_of_pace: bool,
}

/// One account Koyo shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeAccount {
    pub email: String,
    /// Whether it's the account in use, which every device's chats and terminals run as.
    pub in_use: bool,
    /// An estimate of when its token runs out, in milliseconds since the Unix epoch: a year after
    /// it was added, as Koyo can't read a token's real expiry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_expires_at: Option<u64>,
    /// The 7 days first, then the 5 hours when reported, then each model's own weekly limit, as
    /// last read.
    pub windows: Vec<AccountWindow>,
    /// When its usage was last read, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<u64>,
}

/// The accounts `claude_accounts_list` found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeAccountsListOutput {
    pub accounts: Vec<ClaudeAccount>,
}

/// `claude_accounts_list`: the pool's Claude accounts and their usage.
#[derive(Debug)]
pub struct ClaudeAccountsList;

impl Operation for ClaudeAccountsList {
    const NAME: &'static str = "claude_accounts_list";
    const TITLE: &'static str = "List Claude accounts";
    const SCOPE: Scope = Scope::Read;
    const DESCRIPTION: &'static str = "The Claude accounts Koyo shows in the sidebar (Settings → Accounts) — Claude accounts only; use `google_accounts_list` for Google Antigravity accounts. Each account includes its email, whether it's the account in use (`inUse`), which every device's chats and terminals run as, an estimate of when its token runs out (`tokenExpiresAt`, a year after it was added: Koyo can't read a token's real expiry), and its usage as a chat last reported it: the 7-day window, the 5-hour window when reported, and each model's own weekly window, in percent, with when each resets and when it was read. A window past its reset reads 0% with no reset time, as it starts again only at the next message. No tool changes the accounts: switching, adding and removing are the person's.";
    const HINTS: Hints = Hints::READ;
    const REACH: Reach = Reach::Person;
    type Input = NoInput;
    type Output = ClaudeAccountsListOutput;

    fn summary(output: &ClaudeAccountsListOutput) -> String {
        let listed = count(output.accounts.len(), "Claude account", "Claude accounts");
        match output.accounts.iter().find(|account| account.in_use) {
            Some(in_use) => format!("{listed}, {} in use", in_use.email),
            None => listed,
        }
    }
}

/// One Google Antigravity account profile Koyo shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAccountInfo {
    /// Profile identifier (`"system"` for `~/.gemini`, or an isolated profile id).
    pub id: String,
    /// Email if known, otherwise the profile's display label (e.g. `"Default (~/.gemini)"`).
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// Subscription tier reported by `agy` (e.g. `"Google AI Ultra"`, `"Google AI Pro"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// Whether this profile is active for Antigravity chats.
    pub active: bool,
    /// Passively observed quota windows (`"7 days"`, `"5 hours"`, etc.) as last read.
    pub windows: Vec<AccountWindow>,
    /// When passive quota was last read, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<u64>,
}

/// The Google Antigravity accounts and passive quota readings `google_accounts_list` found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAccountsListOutput {
    /// Whether Koyo's passive `agy` `statusLine` quota tracking is enabled.
    pub tracking_enabled: bool,
    pub accounts: Vec<GoogleAccountInfo>,
    /// Explains why quota windows may be empty (e.g. `agy acp` does not yet emit quota over ACP;
    /// passive readings arrive from interactive `agy` CLI `statusLine` hooks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `google_accounts_list`: the Google Antigravity accounts Koyo keeps and their passive quota.
#[derive(Debug)]
pub struct GoogleAccountsList;

impl Operation for GoogleAccountsList {
    const NAME: &'static str = "google_accounts_list";
    const TITLE: &'static str = "List Google Antigravity accounts";
    const SCOPE: Scope = Scope::Read;
    const DESCRIPTION: &'static str = "The Google Antigravity accounts Koyo shows in the sidebar (Settings → Accounts): each profile's label, email, subscription tier (`plan`), whether it is active, and its quota windows (`7 days`, `5 hours`, etc.) read via `agy --print /usage`, `agy`'s `statusLine` hook, or ACP metadata. Use this tool (not `claude_accounts_list`) when asked about Google, Gemini, or Antigravity usage. Switching and adding Google accounts stays manual with the person.";
    const HINTS: Hints = Hints::READ;
    const REACH: Reach = Reach::Person;
    type Input = NoInput;
    type Output = GoogleAccountsListOutput;

    fn summary(output: &GoogleAccountsListOutput) -> String {
        let listed = count(output.accounts.len(), "Google account", "Google accounts");
        match output.accounts.iter().find(|account| account.active) {
            Some(active) => format!("{listed}, {} active", active.label),
            None => listed,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_account_carries_only_what_it_knows() {
        let output = ClaudeAccountsListOutput {
            accounts: vec![ClaudeAccount {
                email: "ana@example.com".into(),
                in_use: true,
                token_expires_at: Some(1_830_000_000_000),
                windows: vec![AccountWindow {
                    name: "7 days".into(),
                    percent: None,
                    resets_at: Some(1_800_000_000_000),
                    ahead_of_pace: false,
                }],
                read_at: None,
            }],
        };
        assert_eq!(
            serde_json::to_value(&output).unwrap(),
            json!({
                "accounts": [{
                    "email": "ana@example.com", "inUse": true,
                    "tokenExpiresAt": 1_830_000_000_000_u64,
                    "windows": [{ "name": "7 days", "percent": null, "resetsAt": 1_800_000_000_000_u64, "aheadOfPace": false }],
                }]
            })
        );
        assert_eq!(
            ClaudeAccountsList::summary(&output),
            "1 Claude account, ana@example.com in use"
        );
    }
}
