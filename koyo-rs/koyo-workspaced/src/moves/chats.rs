//! Step 8 of a move from this host (`docs/hosts.md` 4.3, 5.1): the worktree's chats, held here,
//! handed to the destination's agent host piece by piece as this host's gives them, each taken
//! in there as it comes, filed under the checkout's folder there. The source relays them,
//! reaching the destination's agent host through its own gateway as it reaches the destination's
//! service (H9), and only once there's a piece to take in.

use std::path::Path;

use koyo_agent_wire::protocol::moves::{Arrival, Place};
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::Failure;

use super::reach::Names;
use crate::agents::{self, Hold, Taker};
use crate::host::Host;
use crate::service::Service;

/// The move the chats are told of: from the checkout at `here` on this host to the one at
/// `there` on the destination, a host of the system said with it, with the ignored files
/// `files`, both hosts named as the pool names them.
pub(super) fn arrival(
    names: &Names,
    here: &Path,
    (there, system): (&Path, &str),
    files: &[String],
) -> Arrival {
    Arrival {
        from: Place {
            host: names.here.clone(),
            system: Host::system().to_owned(),
            folder: agents::cwd(here),
        },
        to: Place {
            host: names.there.clone(),
            system: system.to_owned(),
            folder: agents::cwd(there),
        },
        files: files.to_vec(),
    }
}

/// Hands the chats `hold` holds to the agent host of `to`, arriving as `arrival` says, piece by
/// piece until the last.
pub(super) fn hand_over(
    service: &Service,
    hold: &Hold,
    to: DeviceId,
    arrival: &Arrival,
) -> Result<(), Failure> {
    let Some(first) = hold.hand_over()? else {
        return Ok(());
    };
    let taker = Taker::reach(&service.gateway, to, &service.release)?;
    let mut next = Some(first);
    while let Some(piece) = next {
        taker.take_in(arrival, piece)?;
        next = hold.hand_over()?;
    }
    Ok(())
}
