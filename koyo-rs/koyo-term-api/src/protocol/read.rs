//! What a client reads of the host through its session rather than from the host's files, which
//! a client on another machine doesn't have: a terminal's logs and screenshots, and the daemon's
//! diagnostics.

/// Where a log read starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFrom {
    /// Among the log's newest this many bytes, at the first whole line.
    Tail(u64),
    /// At this offset, where an earlier read's `next` said to read on from.
    Offset(u64),
}

/// The daemon as `Diagnostics` reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostics {
    /// The release of Koyo the daemon came with.
    pub release: String,
    /// Its build (`DAEMON_VERSION`).
    pub daemon_version: u32,
    pub pid: u32,
    pub started_ms: u64,
    /// Its sessions.
    pub sessions: u32,
    /// The terminals it remembers, running or not.
    pub terminals: u32,
    /// Why the login shell's environment couldn't be read for the terminals, when it
    /// couldn't: they get the daemon's own.
    pub environment_error: Option<String>,
    /// The newest whole lines of its log.
    pub log: Vec<String>,
}
