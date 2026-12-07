//! The terminal daemon's local half: its folder (`paths`) and the app's own daemon, which only
//! the app starts and stops (`own`), on top of the wire every client speaks
//! (`koyo_term_wire`), which is re-exported here whole, so the daemon, the app and the MCP
//! relay name both from one crate. See `docs/terminals.md`.

pub mod own;
pub mod paths;

pub use koyo_term_wire::*;
pub use own::{DaemonCommand, OwnDaemon};
pub use paths::TermDir;
