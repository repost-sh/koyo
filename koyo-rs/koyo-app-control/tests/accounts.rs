//! The accounts are the person's (`docs/claude-accounts.md` 6): agents read them, and no
//! operation switches, adds, removes or replaces one's token, or changes how they're tracked.

use koyo_app_control::{Command, Scope, infos};
use serde_json::json;

#[test]
fn no_operation_changes_the_claude_accounts() {
    let accounts: Vec<_> = (infos().into_iter())
        .filter(|info| info.name.contains("account"))
        .map(|info| (info.name, info.scope))
        .collect();
    assert_eq!(
        accounts,
        [
            ("claude_accounts_list", Scope::Read),
            ("google_accounts_list", Scope::Read),
        ]
    );
    let refused = Command::parse("settings_set", json!({ "accounts": { "trackGoogleQuota": false } }));
    assert!(refused.unwrap_err().message.contains("unknown field"));
}
