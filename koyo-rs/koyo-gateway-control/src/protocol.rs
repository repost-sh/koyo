//! The local protocol, on the gateway's Unix socket (`docs/remote.md` 5.1): how the app, and
//! anything else running as the person, works the gateway. The client says [`LocalHello`] and
//! the daemon [`Welcome`]; then each [`Request`] gets one reply, `Result<T, Failure>` with the
//! `T` its variant names. After a [`Request::Connect`] answered `Ok`, the connection is a pipe
//! to the service on the host named, and carries that service's own bytes both ways. After a
//! [`Request::Watch`] answered `Ok`, it carries a [`Snapshot`] each time the gateway's state
//! changes, and takes no more requests. After a [`Request::Update`] answered `Ok`, it carries
//! what the host asked says, frame by frame ([`update::Said`]), until it ends.
//!
//! The pool's records (`docs/hosts.md` 5.2) are for this user's processes to write, read and
//! follow here: [`Request::Write`], [`Request::Records`], [`Request::Follow`] and
//! [`Request::Contents`]. Records and contents go a page or a piece at a time, as frames hold
//! 1 MiB at most.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use koyo_gateway_wire::records::{Bytes, Key, Kind, PAGE, Record};
use koyo_gateway_wire::{
    Behind, DeviceId, JoinCode, Refusal, Secret, Service, Sha256, System, random,
};
use koyo_gateway_wire::update;
use serde::{Deserialize, Serialize};

/// The daemon's version, in [`Welcome::version`]: a client meets a daemon of its own build's
/// version or has it replaced. Any change to what the daemon runs bumps it
/// (`script/daemon-version`).
pub const DAEMON_VERSION: u32 = 25;

/// The client's first frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalHello {
    /// The [`DAEMON_VERSION`] the client was built with. A daemon of another one takes only
    /// [`Request::Stop`] from it.
    pub version: u32,
}

/// The daemon's answer to [`LocalHello`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub version: u32,
    /// The release the gateway came with, which it says in every hello on the wire.
    pub release: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Replies [`Status`].
    Status,
    /// A code that admits one device once, for `lifetime`: one that joins the pool with it, or
    /// a member that presents it. Replies [`Code`], whose id the feed names the device it
    /// admitted by ([`Snapshot::admitted`]).
    MintCode { lifetime: Duration },
    /// Presents `code` to the gateway at `address`, which showed it; the two pools merge. A join
    /// that `follows` makes this device a host following the device that showed the code, which
    /// it records (`koyo_gateway_wire::kinds::FOLLOWS`): a host's command line joins so, Koyo's
    /// window doesn't. Replies [`Joined`].
    Join {
        address: SocketAddr,
        code: Secret,
        follows: bool,
    },
    /// Replies the members, `Vec<Member>`.
    Pool,
    /// Removes `device` from the pool for good. Replies `()`.
    Remove { device: DeviceId },
    /// Stops the daemon. Replies `()`.
    Stop,
    /// Reaches `service` on `host`; after the reply `()` the connection is a pipe to it.
    Connect { host: DeviceId, service: Service },
    /// Follows the gateway's state. Replies the whole of it, a [`Snapshot`]; after that the
    /// connection carries the whole again, a `Snapshot` frame, each time it changes, until it
    /// ends, and takes no more requests.
    Watch,
    /// Turns the option to keep the Mac awake while it is plugged in on or off
    /// (`docs/remote.md` 7.4). Replies `()`; [`Failure::NoStayAwake`] where the system has no
    /// such option.
    StayAwake { on: bool },
    /// Asks `host` to update as `request` says (`docs/remote.md` 7.6), whatever wire number it
    /// speaks. Replies `()` once the host proved its key and has the request; after that the
    /// connection carries what the host says, an [`update::Said`] frame each, until it ends, and
    /// takes no more requests. A host whose gateway restarts into the release ends it then.
    Update {
        host: DeviceId,
        request: update::Request,
    },
    /// Writes records, together: those of the [`Writes`] frames that follow, a page each up to
    /// the last, each page followed by the contents its [`Put::Contents`] say, in order, in
    /// [`Piece`](koyo_gateway_wire::contents::Piece) frames, which the gateway keeps by their
    /// hash. Each record is signed by this device and stamped now, later than any record of its
    /// key the gateway knows of, so it wins over what it holds: unless the record it holds of the
    /// key says what its `put` says already, which it keeps, as saying it again says nothing new.
    /// They're saved and passed on at once. Replies `()`, then the record of each key held now,
    /// in the order written, in [`Page`] frames; then takes requests again.
    Write,
    /// Reads the records of `kind` held now. Replies `()`, then them in [`Page`] frames; then
    /// takes requests again.
    Records { kind: Kind },
    /// Follows the records of `kinds`. Replies `()`, then the records of those kinds held now in
    /// [`Page`] frames; then each change to them, a [`Followed`] frame each, in the order the
    /// gateway took them, until the connection ends. It takes no more requests.
    Follow { kinds: Vec<Kind> },
    /// Reads the contents named `sha256`. Replies their size, `u64`, then the contents in
    /// [`Piece`](koyo_gateway_wire::contents::Piece) frames; [`Failure::NoContents`] when it
    /// keeps none by that hash.
    Contents { sha256: Sha256 },
}

/// Some of the records a [`Request::Write`] writes, at most [`PAGE`]; the last page says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Writes {
    pub writes: Vec<Write>,
    pub last: bool,
}

/// A record a [`Request::Write`] writes: of `key`, what `put` says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Write {
    pub key: Key,
    pub put: Put,
}

/// What a [`Write`] says of its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Put {
    Bytes(Bytes),
    /// Contents of `size` bytes, which follow its page; `executable` when they're a file that
    /// runs as a program.
    Contents { size: u64, executable: bool },
    Removed,
}

/// Some of the records of a kind held as a read or a follow began, at most
/// [`PAGE`](koyo_gateway_wire::records::PAGE); the last page says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub records: Vec<Record>,
    pub last: bool,
}

impl Page {
    /// `records` as pages: one, empty and last, for none.
    pub fn all(records: &[Record]) -> Vec<Page> {
        let count = records.len().div_ceil(PAGE).max(1);
        (0..count)
            .map(|n| Page {
                records: records.iter().skip(n * PAGE).take(PAGE).cloned().collect(),
                last: n + 1 == count,
            })
            .collect()
    }
}

/// A change to the records of the kinds a client follows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Followed {
    /// Records taken, each newer than the one held of its key before, at most
    /// [`PAGE`](koyo_gateway_wire::records::PAGE).
    Taken(Vec<Record>),
    /// Keys whose record went with its device, removed from the pool: nothing is said of them
    /// now. At most [`PAGE`](koyo_gateway_wire::records::PAGE).
    Dropped(Vec<Key>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub device: DeviceId,
    pub name: String,
    pub listening: Listening,
    /// Whether the gateway keeps the Mac awake while it is plugged in; `None` where the system
    /// has no such option, as on Linux, and on a gateway on no network ([`Listening::Off`]).
    pub stay_awake: Option<bool>,
}

/// The gateway's state as a whole: what [`Request::Status`] and [`Request::Pool`] answer, the
/// count of this device's own joins, and the devices its codes admitted. A member that joined
/// since the snapshot before is one listed now and not then, under the same count; a snapshot
/// under another count lists the pool this device's own join brought, which nothing joined: a
/// reader starts from it, as from the first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub status: Status,
    pub members: Vec<Member>,
    /// How many times this device joined a pool with a code since its gateway started, raised
    /// with the pool the join merged in and kept in memory only: equal or not is all it says.
    pub joins: u64,
    /// The device each code this gateway showed admitted, while the code's lifetime lasts, in
    /// the order they were admitted; each listed only once the pool lists its device. Kept in
    /// memory only.
    pub admitted: Vec<Admitted>,
}

/// A device a code this gateway showed admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Admitted {
    /// The code's id, as [`Code::id`] says it.
    pub code: CodeId,
    pub device: DeviceId,
    /// Whether it joined the pool with the code; else it was a member already, as a host added
    /// again is.
    pub joined: bool,
}

/// Where the gateway listens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Listening {
    /// On these addresses, the one a code carries first.
    At(Vec<SocketAddr>),
    /// Nowhere: Tailscale's interface isn't there.
    Absent,
    /// Nowhere: the interface is there and the system wouldn't let the gateway listen on it,
    /// as when another install has the port.
    Failed(String),
    /// Nowhere, and it calls no one: remote access is off here, and the gateway is on no network
    /// (`koyo_gateway::config`), keeping the pool's records for this machine alone.
    Off,
}

/// A code to join the pool by: the showing gateway's address and a one-time secret, and the
/// id its gateway names it by once it admitted a device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code {
    pub id: CodeId,
    pub address: SocketAddr,
    pub secret: Secret,
    pub lifetime: Duration,
}

/// A code's id: drawn at random, so neither the code's secret nor a code shown before its
/// gateway started again can be read from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CodeId(u64);

impl CodeId {
    /// A new id, from the system's secure random source.
    pub fn new() -> io::Result<CodeId> {
        Ok(CodeId(u64::from_le_bytes(random()?)))
    }
}

impl Code {
    /// The code as a device presents it, without its lifetime.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Joined {
    /// The pool's members once the two merged.
    pub members: usize,
    /// Whether this device joined the pool with the code; else it was a member already, as a
    /// host added again is.
    pub joined: bool,
}

/// A device of the pool, as this gateway knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub device: DeviceId,
    pub name: String,
    /// Where its gateway listens, as it last said; `None` for a phone.
    pub address: Option<SocketAddr>,
    /// The system it runs, as it said it, which the pool keeps while it's away; `None` while
    /// the pool has only an entry it signed before devices said their system, until it next
    /// starts and says it.
    pub system: Option<System>,
    /// Whether this gateway's control connection to it is up.
    pub connected: bool,
    /// Whether it is this gateway's own device.
    pub this_device: bool,
    /// Which of this device and it is behind, and the release that side needs, when a call this
    /// gateway made to it found their wire numbers differ. `None` when no call since the gateway
    /// started did, or a call between the two agreed since, whichever side made it.
    pub behind: Option<Behind>,
}

/// What went wrong with a request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// The gateway listens nowhere: Tailscale's interface isn't there.
    NoNetwork,
    /// The gateway is on no network, remote access being off here ([`Listening::Off`]): it
    /// shows no code, calls no one and keeps nothing awake.
    Off,
    UnknownDevice(DeviceId),
    /// A member with no address: a phone, or a computer that never listened.
    NotAHost(DeviceId),
    Unreachable {
        address: SocketAddr,
        detail: String,
    },
    /// The other gateway refused this one.
    Refused(Refusal),
    /// The gateway at the member's address proved another key.
    WrongKey {
        expected: DeviceId,
        found: DeviceId,
    },
    /// The other side speaks another wire number: which side is behind, and the release it
    /// needs.
    Wire(Behind),
    /// The daemon is another build's, which takes only `Stop`.
    OtherVersion {
        daemon: u32,
    },
    /// The system has no option to stay awake while plugged in: it's a Mac's.
    NoStayAwake,
    /// This gateway keeps no contents by that hash.
    NoContents(Sha256),
    Failed(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::NoNetwork => f.write_str("Tailscale isn't running here."),
            Failure::Off => f.write_str("remote access is off here"),
            Failure::UnknownDevice(device) => write!(f, "no device {device} in the pool"),
            Failure::NotAHost(device) => write!(f, "{device} isn't a host: it listens nowhere"),
            Failure::Unreachable { address, detail } => {
                write!(f, "can't reach {address}: {detail}")
            }
            Failure::Refused(refusal) => write!(f, "{refusal}"),
            Failure::WrongKey { expected, found } => write!(
                f,
                "the gateway at that address is {found}, not the member {expected}"
            ),
            Failure::Wire(behind) => write!(f, "{behind}"),
            Failure::OtherVersion { daemon } => {
                write!(
                    f,
                    "the gateway running is another build's, version {daemon}"
                )
            }
            Failure::NoStayAwake => {
                f.write_str("staying awake while plugged in is an option of a Mac's")
            }
            Failure::NoContents(sha256) => write!(f, "this host keeps no contents {sha256}"),
            Failure::Failed(detail) => f.write_str(detail),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mismatch_names_the_release_the_side_behind_needs() {
        let behind = Failure::Wire(Behind::ThisDevice {
            needs: "1.9".parse().unwrap(),
        });
        assert_eq!(behind.to_string(), "Needs Koyo 1.9 or later.");
        let ahead = Failure::Wire(Behind::ThatDevice {
            needs: "1.9".parse().unwrap(),
        });
        assert_eq!(ahead.to_string(), "That device needs Koyo 1.9 or later.");
    }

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
