//! The gateway's local half (`docs/remote.md` 5.1): its folder, the local protocol on its Unix
//! socket, and that protocol's blocking client, on top of the wire every device speaks
//! (`koyo_gateway_wire`), which is re-exported here whole, so the gateway and its local callers
//! name both from one crate.
//!
//! On the local socket a connection opens with the daemon's version, carries requests and their
//! replies, after `Connect` carries the service's bytes, after `Watch` the gateway's state each
//! time it changes, and after `Update` what the host asked to update says. Its frames are the
//! wire's (`framing`).

pub mod client;
pub mod paths;
pub mod protocol;

pub use client::{Client, ClientError, Snapshots, Updating};
pub use koyo_gateway_wire::{
    Admission, Ask, AskRefused, Behind, Challenge, ControlMessage, DEFAULT_PORT, DeviceId, Dial,
    DialError, Dialed, Entry, FrameError, Full, Greeting, HEARTBEAT, Hello, HelloBack, Intent,
    JoinCode, KeyPair, Label, MAX_KEYS, Name, Pool, Proof, Refusal, Release, SILENT_BEATS, Secret,
    Service, Side, Signature, Signer, Transcript, Verdict, WIRE, dial, random,
};
pub use koyo_gateway_wire::{device, framing, kept, pool, secret, text, update, wire};
pub use paths::GatewayDir;
pub use protocol::{
    Code, DAEMON_VERSION, Failure, Joined, Listening, LocalHello, Member, Request, Snapshot,
    Status, Welcome,
};
