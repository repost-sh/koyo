//! What a client reads of the host through its session rather than from the host's files, which
//! a client on another machine doesn't have: a terminal's logs.

/// Where a log read starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFrom {
    /// Among the log's newest this many bytes, at the first whole line.
    Tail(u64),
    /// At this offset, where an earlier read's `next` said to read on from.
    Offset(u64),
}
