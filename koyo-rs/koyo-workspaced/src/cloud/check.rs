//! The network check (`docs/cloud.md` 3.1): a container of Incus's Debian 13 image on Koyo's
//! bridge gets an address, which its start waits for (`run::up`), then resolves a name and
//! connects out over HTTPS, before the base is built, which needs all three. The container is
//! removed however the check ends, and one an earlier check left, stopped part way, before it's
//! made.

use koyo_incus::Client;
use koyo_workspace_control::{Check, Unready};

use super::objects::BRIDGE;
use super::prepare::unready;
use super::run::{self, Down};

/// The check's container, in the project `koyo-environments`.
pub const CHECKER: &str = "network-check";
/// What the check runs in its container once it's up: its exit status says what failed (4, 5).
const SCRIPT: &str = include_str!("network-check.sh");

/// Proves a container of `client`'s project, on Koyo's bridge, has a network; or says what it
/// lacks.
pub fn network(client: &Client) -> Result<(), Unready> {
    run::remove(client, CHECKER).map_err(|error| unready(&error))?;
    let checked = run::start(client, CHECKER)
        .and_then(|()| run::script(client, CHECKER, SCRIPT).map_err(Down::Incus));
    let removed = run::remove(client, CHECKER);
    let ran = checked.map_err(|down| match down {
        Down::Incus(error) => unready(&error),
        Down::NoAddress => no_network(Check::Address),
        Down::Stopped | Down::Silent | Down::Unstarted(_) => Unready::Failed {
            detail: format!("The network check couldn't run. {down}"),
        },
    })?;
    removed.map_err(|error| unready(&error))?;
    let failed = match ran.status {
        0 => return Ok(()),
        4 => Check::Name,
        5 => Check::Https,
        status => {
            return Err(Unready::Failed {
                detail: format!("The network check exited with {status}: {}", ran.said),
            });
        }
    };
    Err(no_network(failed))
}

/// A container on Koyo's bridge lacks what `failed` proves.
fn no_network(failed: Check) -> Unready {
    Unready::NoNetwork {
        bridge: BRIDGE.to_owned(),
        failed,
    }
}
