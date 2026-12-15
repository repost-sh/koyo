//! The wire between gateways, and from a phone to a gateway (`docs/remote.md` 5.3, 5.5).
//!
//! A connection opens with a hello each way. The caller's [`Hello`] says what the connection is
//! for and carries a challenge; the host's [`HelloBack`] proves its key by signing that
//! challenge and carries one of its own; the caller's [`Proof`] signs the host's; the host's
//! [`Verdict`] admits the caller, takes it into the pool for a code, or refuses it. What each
//! side signs names both keys and both ends of the connection as that side sees them
//! ([`Transcript`]), so a signature made on one connection proves nothing on another.
//!
//! Every hello's first two fields are its wire number and the release it came with, and a host
//! whose number differs answers with those two alone ([`Greeting`]), in the form every number
//! keeps: so the side that is behind is always told which release it needs.
//!
//! After the verdict, a control connection carries [`ControlMessage`]s both ways; a service
//! connection carries the service's own bytes, which the gateway doesn't read, but for the
//! app's, which carries HTTP/2 whose calls the gateway passes on one by one, each naming the
//! caller; a contents connection carries the contents the caller wants (`contents`).

use std::cmp::Ordering;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::device::{Challenge, DeviceId, Signature};
use crate::pool::{Entry, Pool};
use crate::records::Record;
use crate::secret::Secret;
use crate::text::Release;

/// The wire's number. It changes when what's on the wire changes, the hello's two first fields
/// and [`Greeting`] excepted, which never do. 2 brought the pool's records and the contents
/// connection, and the control connection's word on whether its caller keeps the records; 3 the
/// system each device says in its entry in the pool; 4 the Claude tokens each server is paired
/// with, which its gateway runs Claude on; 5 one token per account, on its account's record,
/// which every device runs Claude on while the account is in use.
pub const WIRE: u32 = 5;

/// The port a gateway listens on unless told another.
pub const DEFAULT_PORT: u16 = 6278;

/// How often a [`ControlMessage::Beat`] goes out on a control connection, each way, unless a
/// side is told another.
pub const HEARTBEAT: Duration = Duration::from_secs(5);

/// How many heartbeats a peer may let pass without a word on its control connection before it
/// counts as gone: its connection is closed, and a gateway closes its service connections too.
pub const SILENT_BEATS: u32 = 3;

/// What every hello starts with, and all a host says to a hello of another number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Greeting {
    pub wire: u32,
    pub release: Release,
}

impl Greeting {
    /// This build's, released as `release`.
    pub fn this(release: &Release) -> Greeting {
        Greeting {
            wire: WIRE,
            release: release.clone(),
        }
    }
}

/// Which of two sides whose wire numbers differ is behind, and the release it needs: the one the
/// side ahead came with (`docs/remote.md` 5.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Behind {
    /// This side: it needs the other side's release.
    ThisDevice { needs: Release },
    /// The other side: it needs this side's release.
    ThatDevice { needs: Release },
}

impl Behind {
    /// Between this side, which said `ours`, and the other, which said `theirs`: the side of the
    /// lower number is behind. `None` when the numbers agree.
    pub fn between(ours: &Greeting, theirs: &Greeting) -> Option<Behind> {
        match theirs.wire.cmp(&ours.wire) {
            Ordering::Equal => None,
            Ordering::Greater => Some(Behind::ThisDevice {
                needs: theirs.release.clone(),
            }),
            Ordering::Less => Some(Behind::ThatDevice {
                needs: ours.release.clone(),
            }),
        }
    }
}

/// "Needs Koyo 1.9 or later." of this side, "That device needs Koyo 1.9 or later." of the other.
impl fmt::Display for Behind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Behind::ThisDevice { needs } => write!(f, "Needs Koyo {needs} or later."),
            Behind::ThatDevice { needs } => write!(f, "That device needs Koyo {needs} or later."),
        }
    }
}

/// A host's daemons a caller can reach through its gateway.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    /// The terminal daemon.
    Terminals,
    /// The agent host.
    Chats,
    /// The workspace service (`docs/remote.md` 7.2).
    Workspace,
    /// The Mac's app, `koyo.app.v1`: its layouts, panes and settings, as a device of the pool
    /// changes and follows them. Its calls are passed on one by one, each naming the device it
    /// came from, rather than as bytes the gateway doesn't read.
    App,
}

impl Service {
    pub const ALL: [Service; 4] = [
        Service::Terminals,
        Service::Chats,
        Service::Workspace,
        Service::App,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Service::Terminals => "terminals",
            Service::Chats => "chats",
            Service::Workspace => "workspace",
            Service::App => "app",
        }
    }
}

impl fmt::Display for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Service {
    type Err = String;

    fn from_str(name: &str) -> Result<Service, String> {
        Service::ALL
            .into_iter()
            .find(|service| service.name() == name)
            .ok_or_else(|| {
                format!("no service {name}; the services are terminals, chats, workspace, app")
            })
    }
}

/// What a connection is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    /// The one connection a pair keeps: the pool, its changes, the heartbeat; and the pool's
    /// records, both ways, only where the caller keeps them, as a gateway does and a phone
    /// doesn't, which has no use for them and so isn't handed the secrets among them. The host
    /// keeps them: only a gateway answers a call.
    Control { keeps_records: bool },
    /// One daemon connection, forwarded to the service's socket.
    Service(Service),
    /// A caller that keeps the pool's records fetching the contents they name (`contents`):
    /// one that keeps none is sent no records, and so has none to fetch.
    Contents,
}

/// The caller's hello. Its strings are bounded where they're decoded (`text`), so a caller that
/// has proven nothing can't make the host hold or log more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub wire: u32,
    pub release: Release,
    /// The key the caller says it holds, proven by its [`Proof`].
    pub key: DeviceId,
    /// For the host to sign.
    pub challenge: Challenge,
    pub intent: Intent,
    /// The caller on itself, signed by its key: its name and where it listens, the address
    /// `None` for a phone. Taken only from a member, or from a caller its code admits, and
    /// only where it holds for the key (`pool`).
    pub entry: Entry,
}

/// The host's answer to a hello of its own number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloBack {
    pub wire: u32,
    pub release: Release,
    pub key: DeviceId,
    /// For the caller to sign.
    pub challenge: Challenge,
    /// The host's signature of the [`Transcript`] over the caller's challenge.
    pub proof: Signature,
}

/// The caller's signature of the [`Transcript`] over the host's challenge, and the code it
/// presents to join. The code goes out only once the host has proven its key on this very
/// connection, so a machine relaying an address never reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub proof: Signature,
    pub code: Option<Secret>,
}

/// The host's last word in the hello. Admitting a member, it gives its own entry, signed, as the
/// caller gave its in the hello, so the member finds the host where it is now. Admitting for a code, it
/// gives its whole pool, the caller in it: the caller's side of the merge is done before the
/// call returns, and the caller's pool reaches the host as every control connection opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// A member: the connection goes on.
    Admitted(Entry),
    /// The code was good: the caller is a member now, and the connection goes on.
    Joined(Pool),
    /// Nothing more on this connection.
    Refused(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    NotInPool,
    /// Removed for good: the key is never admitted again.
    Removed,
    /// Wrong, spent, expired, or its tries used up.
    CodeRefused,
    /// The caller's signature didn't prove the key it named.
    BadProof,
    /// The caller's entry wasn't signed by its key, or names an address off the network.
    BadEntry,
    /// The host couldn't take the caller's entry into its pool, and says why: the pool is full,
    /// or the host couldn't save it.
    Unchanged(String),
    NotOffered(Service),
    /// The service's socket didn't take the connection.
    ServiceDown(Service, String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotInPool => f.write_str("this device isn't in that host's pool"),
            Refusal::Removed => f.write_str("this device was removed from the pool"),
            Refusal::CodeRefused => f.write_str("That code didn't work."),
            Refusal::BadProof => f.write_str("the key wasn't proven"),
            Refusal::BadEntry => f.write_str(
                "this device's entry wasn't its key's, or names an address off the network",
            ),
            Refusal::Unchanged(detail) => {
                write!(f, "that host couldn't take this device in: {detail}")
            }
            Refusal::NotOffered(service) => write!(f, "that host doesn't offer {service}"),
            Refusal::ServiceDown(service, detail) => {
                write!(f, "{service} isn't running on that host: {detail}")
            }
        }
    }
}

/// Which side signs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Caller,
    Host,
}

/// What a proof is for. What a side signs starts with a label of its own, so a proof made for
/// one is none for the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// The hello's: `koyo gateway proof\0`, then the wire's number, so a proof made at one number
    /// is none at another.
    Hello,
    /// The request to update's (`update`): `koyo gateway update\0`, which holds no wire number, so
    /// the proofs are the same whatever number either side speaks.
    Update,
}

/// One connection as both its ends see it: each side's key and address. What a side signs is
/// this and the other's challenge, so a signature binds both keys and both ends, and one made
/// for a connection a machine in between holds open fails on the connection it relays to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transcript {
    pub caller: DeviceId,
    pub caller_address: SocketAddr,
    pub host: DeviceId,
    pub host_address: SocketAddr,
}

impl Transcript {
    /// The bytes `side` signs to answer `challenge` for `label`: the [`Label`]'s, the side, 1 the
    /// caller and 2 the host, the challenge, then the caller's key, address and port, then the
    /// host's. An address is written as 16 bytes, an IPv4 one mapped into IPv6, and a port as 2,
    /// big-endian. Its form never changes.
    pub fn message(&self, label: Label, side: Side, challenge: &Challenge) -> Vec<u8> {
        let mut out = Vec::with_capacity(160);
        match label {
            Label::Hello => {
                out.extend_from_slice(b"koyo gateway proof\0");
                out.extend_from_slice(&WIRE.to_be_bytes());
            }
            Label::Update => out.extend_from_slice(b"koyo gateway update\0"),
        }
        out.push(match side {
            Side::Caller => 1,
            Side::Host => 2,
        });
        out.extend_from_slice(challenge.as_bytes());
        for (key, address) in [
            (&self.caller, self.caller_address),
            (&self.host, self.host_address),
        ] {
            out.extend_from_slice(key.as_bytes());
            let ip = match address.ip() {
                IpAddr::V4(ip) => ip.to_ipv6_mapped().octets(),
                IpAddr::V6(ip) => ip.octets(),
            };
            out.extend_from_slice(&ip);
            out.extend_from_slice(&address.port().to_be_bytes());
        }
        out
    }
}

/// What a control connection carries, each way. A merge is taken from any member, a phone
/// included: an entry in it is taken only where its own device signed it (`pool`). Records go
/// only on a connection whose caller keeps them ([`Intent::Control`]), and a record is taken
/// only where its own device signed it and that device is a member (`records`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlMessage {
    /// The sender's whole pool when the connection opens, and each change after.
    Merge(Pool),
    /// A page of the sender's records, at most [`PAGE`](crate::records::PAGE): its whole set,
    /// page after page, right after its pool when the connection opens, then each record it
    /// takes; only where the caller keeps them.
    Records(Vec<Record>),
    /// I'm here; sent every heartbeat.
    Beat,
    /// A phone's request.
    Ask { id: u32, ask: Ask },
    /// The host's answer to `Ask` `id`: the pool as it is now.
    Answer {
        id: u32,
        answer: Result<Pool, AskRefused>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    Pool,
    Remove(DeviceId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskRefused {
    UnknownDevice(DeviceId),
    /// The host couldn't change its pool, and says why: it couldn't save it.
    Unchanged(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript() -> Transcript {
        Transcript {
            caller: DeviceId::from_bytes([1; 32]),
            caller_address: "100.64.0.1:50000".parse().unwrap(),
            host: DeviceId::from_bytes([2; 32]),
            host_address: "[fd7a:115c:a1e0::2]:6278".parse().unwrap(),
        }
    }

    fn release(text: &str) -> Release {
        text.parse().unwrap()
    }

    #[test]
    fn what_is_signed_names_the_side_both_keys_and_both_ends() {
        let challenge = Challenge::from_bytes([9; 32]);
        let signed = transcript().message(Label::Hello, Side::Host, &challenge);
        assert_ne!(
            signed,
            transcript().message(Label::Hello, Side::Caller, &challenge)
        );
        let relayed = Transcript {
            caller_address: "100.64.0.7:50000".parse().unwrap(),
            ..transcript()
        };
        assert_ne!(
            signed,
            relayed.message(Label::Hello, Side::Host, &challenge)
        );
        let other = Transcript {
            caller: DeviceId::from_bytes([3; 32]),
            ..transcript()
        };
        assert_ne!(signed, other.message(Label::Hello, Side::Host, &challenge));
    }

    #[test]
    fn the_side_of_the_lower_number_is_behind_and_needs_the_others_release() {
        let old = Greeting {
            wire: 1,
            release: release("1.8"),
        };
        let new = Greeting {
            wire: 2,
            release: release("1.9"),
        };
        let behind = Behind::between(&old, &new).unwrap();
        assert_eq!(
            behind,
            Behind::ThisDevice {
                needs: release("1.9")
            }
        );
        assert_eq!(behind.to_string(), "Needs Koyo 1.9 or later.");
        let ahead = Behind::between(&new, &old).unwrap();
        assert_eq!(
            ahead,
            Behind::ThatDevice {
                needs: release("1.9")
            }
        );
        assert_eq!(ahead.to_string(), "That device needs Koyo 1.9 or later.");
        let same = Greeting {
            release: release("1.9.1"),
            ..new
        };
        assert_eq!(
            Behind::between(&new, &same),
            None,
            "one number, two releases"
        );
    }
}
