//! Calling a host (`docs/remote.md` 5.2, 5.3): plain TCP to its address with a deadline, then the
//! caller's half of the hello, which proves this phone's key and the host's. A call to a member
//! says which side is behind when their wire numbers differ, that the host was set up again when
//! another key answers at its address (4), and that they agree once the member proves its key
//! under this wire number (5.5); a member that says this phone was removed is believed, as any
//! member may remove one.

use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use koyo_pool_api::{DeviceId, Dial, DialError, Dialed, Intent, Refusal, Secret, dial};

use crate::error::PhoneError;
use crate::shared::{Differs, Shared};

/// How long a host may take to take a call.
const CONNECT_WAIT: Duration = Duration::from_secs(5);

/// A connection to `host`, a member, for `intent`, its hello done and the host's entry, as it
/// gave it, taken in.
pub fn reach(
    shared: &Arc<Shared>,
    host: DeviceId,
    intent: Intent,
) -> Result<TcpStream, PhoneError> {
    let address = shared.address_of(host)?;
    let (stream, dialed) = call(shared, address, intent, Some(host), None)?;
    shared.take_in(dialed.host, dialed.admission);
    Ok(stream)
}

/// Calls the host at `address` and says hello: expecting the member `expect`, or with a code,
/// any key.
pub fn call(
    shared: &Shared,
    address: SocketAddr,
    intent: Intent,
    expect: Option<DeviceId>,
    code: Option<Secret>,
) -> Result<(TcpStream, Dialed), PhoneError> {
    let stream = TcpStream::connect_timeout(&address, CONNECT_WAIT).map_err(|error| {
        PhoneError::Unreachable {
            address,
            detail: error.to_string(),
        }
    })?;
    let hello = Dial {
        signer: &shared.key,
        release: &shared.config.build.release,
        intent,
        entry: shared.own.clone(),
        expect,
        code,
    };
    match dial(&stream, hello) {
        Ok(dialed) => {
            if let Some(member) = expect {
                shared.heard(member, None);
            }
            Ok((stream, dialed))
        }
        Err(error) => Err(failure(shared, address, expect, error)),
    }
}

/// What a failed hello means here. A member that refuses this phone has proven its key under
/// this wire number, so the two agree on it.
fn failure(
    shared: &Shared,
    address: SocketAddr,
    expect: Option<DeviceId>,
    error: DialError,
) -> PhoneError {
    match error {
        DialError::Frame(error) => PhoneError::Unreachable {
            address,
            detail: error.to_string(),
        },
        DialError::Mismatch(behind) => {
            if let Some(member) = expect {
                shared.heard(member, Some(Differs::Wire(behind.clone())));
            }
            PhoneError::Wire(behind)
        }
        DialError::WrongKey { expected, found } => {
            shared.heard(expected, Some(Differs::Key));
            PhoneError::WrongKey { expected, found }
        }
        DialError::BadProof => PhoneError::BadProof,
        DialError::Refused(Refusal::Removed) if expect.is_some() => {
            shared.removed();
            PhoneError::Refused(Refusal::Removed)
        }
        DialError::Refused(refusal) => {
            if let Some(member) = expect {
                shared.heard(member, None);
            }
            PhoneError::Refused(refusal)
        }
    }
}
