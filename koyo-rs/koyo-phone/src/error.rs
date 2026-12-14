//! What can stop what the phone was asked to do.

use std::fmt;
use std::net::SocketAddr;

use koyo_app_api::ControlError;
use koyo_gateway_wire::{AskRefused, Behind, DeviceId, Refusal, Service};
use koyo_term_api::Handle;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneError {
    /// Nothing answered at the address in time, or the connection broke before its hello was
    /// done: the host is off, or Tailscale isn't connected.
    Unreachable { address: SocketAddr, detail: String },
    /// The host speaks another wire number: which side is behind, and the release it needs.
    Wire(Behind),
    /// The host at the member's address proved another key.
    WrongKey { expected: DeviceId, found: DeviceId },
    /// The host's signature didn't prove the key it named.
    BadProof,
    /// The host refused this phone. [`Refusal::Removed`] from a member means the phone was
    /// removed, which its state says too.
    Refused(Refusal),
    /// The host refused what it was asked.
    Asked(AskRefused),
    /// No device of the pool has that key.
    UnknownDevice(DeviceId),
    /// The device listens nowhere: it is another phone.
    NotAHost(DeviceId),
    /// No host of the pool is connected to ask.
    NoHost,
    /// No Mac of the pool holds the project of a worktree on that host, a server's: the worktree
    /// has no layout, and its sessions stand alone.
    NoMac(DeviceId),
    /// The host's connection ended, or fell silent, before it answered.
    NoAnswer,
    /// A host's service couldn't do what was asked: it couldn't be reached, speaks another
    /// protocol, or said why. How it stands is in the host's state.
    Service { service: Service, detail: String },
    /// A Mac's app refused what it was asked, as it says it to any client: its code, its
    /// sentence, whether to try again, and what more it says, as the chats at work a close would
    /// stop (`chat_at_work`, with `chats`).
    App(ControlError),
    /// A code that doesn't read as one, and what one reads as.
    Code(String),
    /// A file to send that couldn't be read.
    File(String),
    /// The terminal isn't attached here.
    NotAttached(Handle),
    /// No key goes by that name.
    NoKey(String),
    /// A request that doesn't read as one, and why.
    Request(String),
    /// The phone couldn't do it, and says why: as when the system wouldn't start a thread.
    Failed(String),
}

impl fmt::Display for PhoneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PhoneError::Unreachable { address, detail } => {
                write!(f, "can't reach {address}: {detail}")
            }
            PhoneError::Wire(behind) => write!(f, "{behind}"),
            PhoneError::WrongKey { expected, found } => {
                write!(f, "the host there is {found}, not {expected}")
            }
            PhoneError::BadProof => f.write_str("the host didn't prove its key"),
            PhoneError::Refused(refusal) => write!(f, "{refusal}"),
            PhoneError::Asked(AskRefused::UnknownDevice(device)) => {
                write!(f, "no device {device} in the pool")
            }
            PhoneError::Asked(AskRefused::Unchanged(detail)) => {
                write!(f, "the host couldn't change its pool: {detail}")
            }
            PhoneError::UnknownDevice(device) => write!(f, "no device {device} in the pool"),
            PhoneError::NotAHost(device) => write!(f, "{device} isn't a host: it listens nowhere"),
            PhoneError::NoHost => f.write_str("no host of the pool is connected"),
            PhoneError::NoMac(host) => {
                write!(f, "no Mac of the pool holds the project of that worktree on {host}")
            }
            PhoneError::NoAnswer => f.write_str("the host didn't answer"),
            PhoneError::Service { service, detail } => write!(f, "{service}: {detail}"),
            PhoneError::App(refused) => f.write_str(&refused.message),
            PhoneError::NotAttached(terminal) => write!(f, "{terminal} isn't attached"),
            PhoneError::NoKey(key) => write!(f, "no key is called {key}"),
            PhoneError::Request(detail) => write!(f, "a request that doesn't read: {detail}"),
            PhoneError::Code(detail)
            | PhoneError::File(detail)
            | PhoneError::Failed(detail) => f.write_str(detail),
        }
    }
}

impl std::error::Error for PhoneError {}
