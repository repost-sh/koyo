//! What a gateway says of itself to its own machine's processes, on its socket
//! (`koyo.gateway.v1.GatewayService`): who this device is and where it listens ([`Status`]), the
//! pool's members as it knows them ([`Member`]), the code it shows ([`Code`]) and the devices its
//! codes admitted ([`Admitted`]), and all of it at once as its feed sends it ([`Snapshot`]); what
//! a join came to ([`JoinedPool`]), what a process writes of the pool's records ([`Writing`]) and
//! what it hears of those it follows ([`Followed`]). The blocking client that asks it
//! ([`Client`]) goes through it to another host's gateway too, for that host to update
//! ([`update`]). The gateway writes its [`DAEMON_VERSION`] beside its socket, which a client reads
//! before a word is said to it.

mod client;
mod streams;
mod updating;

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use crate::device::{DeviceId, random};
use crate::records::{Bytes, Key, Record};
use crate::secret::{JoinCode, Secret};
use crate::system::System;
use crate::text::Build;

pub use client::{CALL_WITHIN, Client, JOIN_POOL_WITHIN};
pub use streams::{Following, Snapshots};
pub use updating::{Updating, update};

/// The gateway's build, which it writes beside its socket before it listens
/// (`koyo_daemon::claim`): a client meets a gateway of its own build's or has it replaced
/// (`koyo_gateway_control::OwnGateway`). Any change to what the gateway runs bumps it
/// (`script/daemon-version`).
pub const DAEMON_VERSION: u32 = 28;

/// Who this device is, and where its gateway listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub device: DeviceId,
    pub name: String,
    pub listening: Listening,
    /// Whether the gateway keeps the Mac awake while it is plugged in; `None` where the system
    /// has no such option, as on Linux, and on a gateway on no network ([`Listening::Off`]).
    pub stay_awake: Option<bool>,
}

/// Where the gateway listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listening {
    /// On these addresses, the one a code carries first.
    At(Vec<SocketAddr>),
    /// Nowhere: Tailscale's interface isn't there.
    Absent,
    /// Nowhere: the interface is there and the system wouldn't let the gateway listen on it,
    /// as when another install has the port. Why, in the system's words.
    Failed(String),
    /// Nowhere, and it calls no one: remote access is off here, and the gateway is on no network,
    /// keeping the pool's records for this machine alone.
    Off,
}

/// A device of the pool, as a gateway knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub device: DeviceId,
    pub name: String,
    /// Where its gateway listens, as it last said; `None` for a phone.
    pub address: Option<SocketAddr>,
    /// The system it runs, as it said it, which the pool keeps while it's away.
    pub system: System,
    /// The build it runs, as it said it: one other than this device's can be updated to this one's.
    pub build: Build,
    /// Whether a connection between this gateway and it is up, whichever end opened it.
    pub connected: bool,
    /// Whether it is this gateway's own device.
    pub this_device: bool,
}

/// The gateway's state as a whole, as its feed sends it: its status, the members, the count of
/// this device's own joins, the devices its codes admitted, and the code it shows. A member that
/// joined since the snapshot before is one listed now and not then, under the same count; a
/// snapshot under another count lists the pool this device's own join brought, which nothing
/// joined: a reader starts from it, as from the first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub status: Status,
    pub members: Vec<Member>,
    /// How many times this device joined a pool with a code since its gateway started, raised
    /// with the pool the join merged in and kept in memory only: equal or not is all it says.
    pub joins: u64,
    /// The device each code this gateway showed admitted, while the code's lifetime lasts, in
    /// the order they were admitted; each listed only once the pool lists its device.
    pub admitted: Vec<Admitted>,
    /// The code the gateway shows now, while it lives: none once it ended, by its lifetime, by
    /// admitting a device or by a newer code.
    pub code: Option<CodeId>,
}

/// A device a code the gateway showed admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Admitted {
    /// The code's id, as [`Code::id`] says it.
    pub code: CodeId,
    pub device: DeviceId,
    /// Whether it joined the pool with the code; else it was a member already, as a host added
    /// again is.
    pub joined: bool,
}

/// A code to join the pool by: the showing gateway's address and a one-time secret, and the id
/// its gateway names it by once it admitted a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub id: CodeId,
    pub address: SocketAddr,
    pub secret: Secret,
    pub lifetime: Duration,
}

impl Code {
    /// The code as a device presents it, without its id and lifetime.
    pub fn join_code(&self) -> JoinCode {
        JoinCode {
            address: self.address,
            secret: self.secret,
        }
    }
}

/// As [`JoinCode`] writes it: "100.101.102.103 · 4821 9937", or `{:#}`, what a QR code carries.
impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.join_code(), f)
    }
}

/// A code's id: drawn at random, so neither the code's secret nor a code shown before its
/// gateway started again can be read from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CodeId(pub u64);

impl CodeId {
    /// A new id, from the system's secure random source.
    pub fn new() -> io::Result<CodeId> {
        Ok(CodeId(u64::from_le_bytes(random()?)))
    }
}

/// What a join with a code came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinedPool {
    /// How many members the pool has once the two merged.
    pub members: usize,
    /// Whether this device joined the pool with the code; else it was a member already, as a
    /// host added again is.
    pub joined: bool,
}

/// What a write says of its key.
#[derive(Clone, Copy, Debug)]
pub enum Writing<'a> {
    Bytes(&'a Bytes),
    /// Contents, which the gateway keeps apart by their hash; `executable` when they're a file
    /// that runs as a program.
    Contents {
        contents: &'a [u8],
        executable: bool,
    },
    Removed,
}

/// A change to the records of the kinds a client follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    /// Records taken, each newer than the one held of its key before.
    Taken(Vec<Record>),
    /// Keys whose record went with its device, removed from the pool: nothing is said of them
    /// now.
    Dropped(Vec<Key>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_reads_as_its_address_and_two_groups_of_digits() {
        let code = Code {
            id: CodeId::new().unwrap(),
            address: "100.101.102.103:6278".parse().unwrap(),
            secret: "48219937".parse().unwrap(),
            lifetime: Duration::from_secs(300),
        };
        assert_eq!(code.to_string(), "100.101.102.103 · 4821 9937");
        assert_eq!(format!("{code:#}"), "KOYO:100.101.102.103:6278/48219937");
    }
}
