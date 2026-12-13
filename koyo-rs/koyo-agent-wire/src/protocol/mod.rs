//! The protocol the app speaks with the agent host (`docs/chat.md` 4.3), mirrored from the
//! host's schemas in `koyo-js/koyo-agent-host/src/protocol`. The host's fixtures hold both
//! sides to it (`tests/fixtures.rs`).

pub mod attachments;
pub mod cli;
pub mod events;
mod hello;
pub mod ids;
pub mod limits;
pub mod methods;
pub mod model;
pub mod moves;
pub mod pipes;
pub mod progress;
mod providers;
pub mod requests;
mod summary;
pub mod wire;
