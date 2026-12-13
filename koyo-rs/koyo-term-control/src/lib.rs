//! The terminal daemon's local half: its folder (`paths`) and the app's own daemon, which only
//! the app starts and stops (`own`), on top of what every client and the daemon agree on
//! (`koyo_term_api`), which is re-exported here whole, so the daemon, the app and the MCP
//! relay name both from one crate.

pub mod own;
pub mod paths;

pub use koyo_term_api::*;
pub use own::{DaemonCommand, OwnDaemon};
pub use paths::TermDir;
