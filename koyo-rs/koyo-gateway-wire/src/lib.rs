//! What a device and a gateway agree on over a stream (`docs/remote.md` 4, 5.3, 5.5): a device's
//! key and what it signs, the pool of devices, a code to join it by, the wire between gateways
//! and from a phone, and the caller's half of its hello. Nothing here knows a folder or a local
//! socket, so a phone builds it as a computer does; the gateway's folder and its local protocol
//! are `koyo-gateway-control`'s.
//!
//! Every message travels as one CBOR frame (`framing`). A connection opens with a hello each way
//! whose number and release keep their form across numbers (`wire`); a control connection then
//! carries frames, and a service connection carries the service's own bytes. A request to update
//! is a connection of its own, whose frames keep their form across numbers too (`update`).
//!
//! Beside the pool, the pool's records, which any device of it may write (`records`), of the
//! kinds declared in `kinds`, and the contents they name, fetched on a connection of their own
//! (`contents`).

pub mod contents;
pub mod device;
pub mod dial;
pub mod framing;
pub mod kept;
pub mod kinds;
pub mod pool;
pub mod records;
pub mod secret;
pub mod system;
pub mod text;
pub mod update;
pub mod wire;

pub use device::{Challenge, DeviceId, KeyPair, Signature, Signer, random};
pub use dial::{Admission, Dial, DialError, Dialed, dial};
pub use framing::FrameError;
pub use contents::Sha256;
pub use pool::{Entry, Full, MAX_KEYS, Pool};
pub use records::{Bounded, Bytes, Key, KeyName, Kind, Record, Records, Value};
pub use secret::{JoinCode, Secret};
pub use system::System;
pub use text::{Name, Release};
pub use wire::{
    Ask, AskRefused, Behind, ControlMessage, DEFAULT_PORT, Greeting, HEARTBEAT, Hello, HelloBack,
    Intent, Label, Proof, Refusal, SILENT_BEATS, Service, Side, Transcript, Verdict, WIRE,
};
