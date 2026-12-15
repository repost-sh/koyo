//! The gateway's local half (`docs/remote.md` 5.1): its folder, what it keeps there for the
//! machine's other daemons (`start`, `as_host`), the local protocol on its Unix socket, that
//! protocol's blocking client, and the machine's own gateway, which its clients start (`own`),
//! on top of the wire every device speaks
//! (`koyo_pool_api`), which is re-exported here whole, so the gateway and its local callers
//! name both from one crate.
//!
//! On the local socket a connection opens with the daemon's version, carries requests and their
//! replies, after `Connect` carries the service's bytes, after `Watch` the gateway's state each
//! time it changes, after `Update` what the host asked to update says, and after `Follow` each
//! change to the records it follows. Its frames are the wire's (`framing`).

pub mod as_host;
pub mod client;
pub mod own;
pub mod paths;
pub mod protocol;
pub mod start;

pub use client::{Client, ClientError, ContentsError, Following, Snapshots, Updating, Writing};
pub use koyo_pool_api::{
    Admission, Ask, AskRefused, Behind, Build, Bytes, Challenge, Commit, ControlMessage,
    DEFAULT_PORT, Description, DeviceId, Dial, DialError, Dialed, Entry, FrameError, Full,
    Greeting, HEARTBEAT, Hello, HelloBack, Intent, JoinCode, Key, KeyName, KeyPair, Kind, Label,
    MAX_KEYS, Name, Pool, Proof, Record, Records, Refusal, Release, SILENT_BEATS, Secret, Service,
    Sha256, Side, Signature, Signer, System, Transcript, Value, Verdict, WIRE, dial, random,
};
pub use koyo_pool_api::{
    contents, device, framing, kept, kinds, pool, records, secret, system, text, update, wire,
};
pub use own::OwnGateway;
pub use paths::GatewayDir;
pub use protocol::{
    Admitted, Code, CodeId, DAEMON_VERSION, Failure, Followed, Joined, Listening, LocalHello,
    Member, Page, Put, Request, Snapshot, Status, Welcome, Write, Writes,
};
