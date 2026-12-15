//! What the devices of a pool agree on, whatever they run: a device's key and what it signs
//! (`device`), the pool of devices and each one's word on itself (`pool`), the build it runs
//! (`text`), the pool's records and the contents they name (`records`, `kinds`, `contents`), a
//! code and joining the pool with it (`secret`, `joining`), an update's steps (`update`), why a
//! gateway refused a call (`failure`), and all of these on the wire, `proto/koyo/pool/v1`, whose
//! comments are the reference for each call (`convert`). Nothing here knows a folder or a local
//! socket, so a phone builds it as a computer does; the gateway's folder is
//! `koyo-gateway-control`'s.
//!
//! The old wire stays here until the front door replaces it: every message one CBOR frame
//! (`framing`), a connection opened with a hello each way (`wire`, `dial`), a request to update a
//! connection of its own, and contents fetched on one too.

pub mod contents;
pub mod convert;
pub mod device;
pub mod dial;
pub mod failure;
pub mod framing;
pub mod joining;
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
pub use failure::{ErrorCode, Failure};
pub use framing::FrameError;
pub use contents::Sha256;
pub use joining::{Attempt, JoinError, Joined, Session};
pub use pool::{Description, Entry, Full, MAX_KEYS, Pool};
pub use records::{Bounded, Bytes, Key, KeyName, Kind, Record, Records, Value};
pub use secret::{JoinCode, Secret};
pub use system::System;
pub use text::{Build, Commit, Name, Release};
pub use wire::{
    Ask, AskRefused, Behind, ControlMessage, DEFAULT_PORT, Greeting, HEARTBEAT, Hello, HelloBack,
    Intent, Label, Proof, Refusal, SILENT_BEATS, Service, Side, Transcript, Verdict, WIRE,
};
