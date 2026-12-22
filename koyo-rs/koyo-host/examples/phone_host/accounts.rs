//! The accounts the Mac's app of the phone's tests shows (`mac.rs`): two of Claude's, the first
//! in use with a reading of its windows, and a Google profile in use; and a pick of one, which its
//! follower is then told.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use koyo_app_api::ControlError;
use koyo_app_api::accounts::{AccountPick, PickableAccount, PickableAccounts};
use koyo_app_api::ops::accounts::{Account, AccountProvider, AccountWindow};
use serde_json::Value;

/// The Claude account in use as the app starts, and the other.
pub const ANA: &str = "ana@example.com";
pub const BOB: &str = "bob@example.com";

/// How far past now each window resets, and how long ago its reading was.
const WEEK_LEFT: Duration = Duration::from_hours(3 * 24 + 7);
const HOURS_LEFT: Duration = Duration::from_mins(130);
const READ_AGO: Duration = Duration::from_mins(4);

/// Milliseconds since the Unix epoch of `at`.
fn ms(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or_default()
}

/// The accounts as the app starts.
pub fn listed() -> PickableAccounts {
    let now = SystemTime::now();
    let window = |name: &str, percent: f64, left: Duration| AccountWindow {
        name: name.to_owned(),
        percent: Some(percent),
        resets_at: Some(ms(now + left)),
    };
    let account = |id: &str, provider, name: &str, in_use, windows: Vec<AccountWindow>| {
        let read_at = (!windows.is_empty()).then(|| ms(now - READ_AGO));
        let account = Account {
            provider,
            name: name.to_owned(),
            in_use,
            plan: (provider == AccountProvider::Antigravity).then(|| "Google AI Pro".to_owned()),
            token_expires_at: None,
            windows,
            read_at,
        };
        PickableAccount {
            id: id.to_owned(),
            account,
        }
    };
    let used = vec![window("7 days", 62., WEEK_LEFT), window("5 hours", 81., HOURS_LEFT)];
    let quota = vec![window("7 days", 18., WEEK_LEFT)];
    PickableAccounts {
        accounts: vec![
            account(ANA, AccountProvider::Claude, ANA, true, used),
            account(BOB, AccountProvider::Claude, BOB, false, Vec::new()),
            account("g1", AccountProvider::Antigravity, ANA, true, quota),
        ],
    }
}

/// Makes the account the pick `asked` names the one in use among its provider's in `listed`:
/// what the pick is answered.
pub fn pick(
    listed: &mut PickableAccounts,
    asked: &Value,
) -> Result<serde_json::Result<Value>, ControlError> {
    let pick: AccountPick = serde_json::from_value(asked.clone())
        .map_err(|error| ControlError::invalid_input(error.to_string()))?;
    let theirs = |each: &PickableAccount| each.account.provider == pick.provider;
    if !(listed.accounts.iter()).any(|each| theirs(each) && each.id == pick.id) {
        return Err(ControlError::not_found("The Mac's stand-in has no such account."));
    }
    for each in listed.accounts.iter_mut().filter(|each| theirs(each)) {
        each.account.in_use = each.id == pick.id;
    }
    Ok(Ok(Value::Null))
}
