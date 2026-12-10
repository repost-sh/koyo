//! What a Claude Code or a terminal started on a server gets of the pool: the account it runs as
//! and that server's own token for it, which the gateway's process decides for the machine's
//! daemons as the pool's records change, and writes for them to merge into what they start
//! (`koyo_gateway_control::start`). A Mac gets none: its own login serves, and follows the
//! account in use where Koyo keeps it.

use std::path::Path;

use koyo_gateway_wire::DeviceId;

use super::{AccountKey, HostToken, PoolView};
use crate::Vars;
use crate::credentials::parse_oauth_account;
use crate::oauth::value::str_at;
use crate::paths::global_config_in;

/// The machine's own Claude login, the `oauthAccount` of the global config Claude Code reads
/// in `home` under `vars` (`paths::global_config_in`); `None` with none.
pub fn machine_login(home: &Path, vars: &Vars) -> Option<AccountKey> {
    let oauth = parse_oauth_account(&global_config_in(home, vars))?;
    let email = str_at(&oauth, "emailAddress").filter(|email| !email.is_empty())?;
    Some(AccountKey {
        email: email.to_owned(),
        organization_uuid: str_at(&oauth, "organizationUuid")
            .unwrap_or_default()
            .to_owned(),
    })
}

/// The account a process started now on the server `device` runs as, and the server's token for
/// it, as the pool `pool` says: the account in use, when the server holds a token for it; else
/// the one it runs as, `running`, while it still holds that one's; else the first it holds; none
/// while it holds none. So a server follows the pool's choice as a Mac does, to an account it
/// holds alone.
pub fn server_login<'a>(
    pool: &'a PoolView,
    device: DeviceId,
    running: Option<&AccountKey>,
) -> Option<(&'a AccountKey, &'a HostToken)> {
    let held = pool.tokens.get(&device)?;
    let held_of = |account: Option<&AccountKey>| held.get_key_value(account?);
    (held_of(pool.in_use.as_ref()))
        .or_else(|| held_of(running))
        .or_else(|| held.iter().next())
}
