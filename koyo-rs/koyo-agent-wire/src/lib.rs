//! What the agent host and every client of it agree on over a stream (`docs/chat.md` 5.1): the
//! protocol it speaks, as serde types, the client that speaks it, an open thread's rows as they
//! were last told, and the harnesses its providers are, by name (`harness`). Nothing here draws,
//! starts a host or knows its folder, so a phone builds it as the app does; this machine's own
//! host is `koyo-agent`'s.

pub mod agent_client;
pub mod attachments;
pub mod client;
pub mod details;
pub mod harness;
pub mod protocol;
pub mod replica;
pub mod timeline;
pub mod verbosity;
pub mod words;
pub mod work;
