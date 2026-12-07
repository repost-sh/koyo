//! What a client reads of the host through its connection rather than from the host's files
//! (`docs/remote.md` 6.6): a terminal's logs and screenshots, and the daemon's diagnostics.

use serde::{Deserialize, Serialize};

/// Where a log read starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogFrom {
    /// Among the log's newest this many bytes, at the first whole line.
    Tail(u64),
    /// At this offset, where an earlier read's `next` said to read on from.
    Offset(u64),
}

/// The daemon as `Diagnostics` reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostics {
    /// The release of Koyo the daemon came with.
    pub release: String,
    pub protocol: u32,
    pub daemon_version: String,
    pub pid: u32,
    pub started_ms: u64,
    /// The connections that said hello.
    pub clients: u32,
    /// The terminals it remembers, running or not.
    pub terminals: u32,
    /// Why the login shell's environment couldn't be read for the terminals, when it
    /// couldn't: they get the daemon's own.
    pub environment_error: Option<String>,
    /// The newest whole lines of its log.
    pub log: Vec<String>,
}
