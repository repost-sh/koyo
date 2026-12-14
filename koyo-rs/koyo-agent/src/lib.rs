//! The app's side of the agent host (`docs/chat.md` 5.1): this machine's own host, which only
//! the app starts, replaces and stops (`own`), and reaching it (`client`), on top of what every
//! device speaks to a host (`koyo_agent_wire`), re-exported here whole. Nothing here draws, so
//! all of it is tested without compiling the app.

pub mod client;
pub mod own;

pub use koyo_agent_wire::{
    agent_client, attachments, details, harness, protocol, replica, timeline, verbosity, words,
    work,
};
