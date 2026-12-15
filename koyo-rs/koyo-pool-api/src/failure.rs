//! Why a call to a gateway failed: what kind, which each caller acts on and which names what it
//! needs to, whether the same call may succeed later, and what went wrong as a person reads it.
//! On the wire it's a status of gRPC's own code with a `Failure` among its details
//! (`convert::failure`); to a phone's app, JSON as serde writes it.

use std::fmt;
use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use crate::device::DeviceId;

/// Why a call failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub code: ErrorCode,
    /// What went wrong, as a person reads it.
    pub message: String,
    /// Whether the same call may succeed later without a change by the caller.
    pub retryable: bool,
}

impl Failure {
    /// A failure of `code`, saying `message`, which may succeed later as
    /// [`ErrorCode::retryable`] says.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Failure {
        Failure {
            retryable: code.retryable(),
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

/// What kind of failure, and what it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The gateway listens nowhere: Tailscale's interface isn't there.
    NoNetwork,
    /// Remote access is off here: the gateway is on no network.
    Off,
    /// The device named is a member with no address, which takes no calls.
    NotAHost,
    /// The host at the member's address proved another key, `found`.
    WrongKey { found: DeviceId },
    /// The system has no option to stay awake while plugged in.
    NoStayAwake,
    /// The gateway shows no code now.
    NoCode,
    /// No device of the pool has that key.
    UnknownDevice,
    /// The gateway keeps no contents by that hash.
    NoContents,
    /// The member's address didn't answer.
    Unreachable { address: SocketAddr },
    /// The daemon that serves `package` didn't take the call.
    ServiceDown { package: String },
    /// The caller isn't a member of the pool.
    NotInPool,
    /// The code wasn't the one the gateway shows, or its caller is out of tries.
    CodeRefused,
    /// The pool would hold more than its most keys.
    PoolFull,
    /// The gateway couldn't save the change.
    NotSaved,
    /// The gateway failed at its own part.
    Internal,
    /// The host is updating already.
    Updating,
}

impl ErrorCode {
    /// Whether a call that failed so may succeed later as it is: once the network, the host or its
    /// daemon is back, or an update is over.
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            ErrorCode::NoNetwork
                | ErrorCode::Unreachable { .. }
                | ErrorCode::ServiceDown { .. }
                | ErrorCode::Updating
        )
    }
}
