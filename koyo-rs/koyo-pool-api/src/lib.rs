//! What the devices of a pool agree on, whatever they run: a device's key and what it signs
//! (`device`), the pool of devices and each one's word on itself (`pool`), the build it runs
//! (`text`), the pool's records and the contents they name (`records`, `kinds`, `contents`), a
//! code and joining the pool with it (`secret`, `joining`), an update's steps (`update`), why a
//! gateway refused a call (`failure`), what a gateway says of itself to its machine's processes
//! (`local`), with the blocking client of a gateway's own socket (`local::Client`), and all of
//! these on the wire, `proto/koyo/pool/v1` and `proto/koyo/gateway/v1`, whose comments are the
//! reference for each call (`convert`). Nothing here knows a folder or a local socket, so a phone
//! builds it as a computer does; the gateway's folder is `koyo-gateway-control`'s.

pub mod contents;
pub mod convert;
pub mod device;
pub mod failure;
pub mod joining;
pub mod kept;
pub mod kinds;
pub mod local;
pub mod pool;
pub mod pool_file;
pub mod records;
pub mod secret;
pub mod system;
pub mod text;
pub mod update;

pub use device::{DeviceId, KeyPair, Signature, Signer, random};
pub use failure::{ErrorCode, Failure};
pub use contents::Sha256;
pub use joining::{Attempt, JoinError, Joined, Session};
pub use pool::{Description, Entry, Full, MAX_KEYS, Pool};
pub use records::{Bounded, Bytes, Key, KeyName, Kind, Record, Records, Value};
pub use secret::{DEFAULT_PORT, JoinCode, Secret};
pub use system::System;
pub use text::{Build, Commit, Name, Release};
