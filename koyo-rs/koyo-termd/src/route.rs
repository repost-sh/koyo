//! What each request targets, in one match over every request: one terminal by its handle, a
//! place to open a terminal at, the terminals of a worktree, the worktrees, or the daemon as a
//! whole. The daemon resolves the target against the client's reach (`resolve`) before it carries
//! the request out, so a request can't be added without saying what it reaches.

use std::collections::BTreeSet;

use koyo_term_control::{
    Diagnostics, Handle, LogFrom, LogKind, LogRead, OpenRequest, Selector, Status,
    TerminalSummary, Theme, WorktreeSummary,
};

use crate::request::{Opened, Reply, RequestBody};
use crate::session::Cmd;

pub enum Route {
    /// One terminal, by its handle, and what's asked of it.
    Terminal(Handle, OnTerminal),
    /// A terminal found or made at its place.
    Open {
        open: OpenRequest,
        reply: Reply<Opened>,
    },
    /// The terminals of the worktree a selector names, or of all the client reaches.
    Terminals {
        worktree: Option<Selector>,
        status: Option<Vec<Status>>,
        reply: Reply<Vec<TerminalSummary>>,
    },
    /// The worktrees with terminals.
    Worktrees(Reply<Vec<WorktreeSummary>>),
    /// The daemon as a whole.
    Daemon(Whole),
}

/// What's asked of one terminal.
pub enum OnTerminal {
    /// What its session does, once the terminal is resolved; the command answers the call.
    Session(Cmd),
    Rename {
        name: Option<String>,
        title: Option<String>,
        labels: Option<BTreeSet<String>>,
        reply: Reply<()>,
    },
    Close(Reply<()>),
    ReadLog {
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
        reply: Reply<LogRead>,
    },
    ReadScreenshot {
        path: String,
        reply: Reply<Vec<u8>>,
    },
}

/// What's asked of the daemon as a whole.
pub enum Whole {
    Theme(Theme, Reply<()>),
    Diagnostics {
        log_bytes: u32,
        reply: Reply<Diagnostics>,
    },
    Shutdown(Reply<()>),
}

/// What `body` targets.
pub fn route(body: RequestBody) -> Route {
    let session = |handle, cmd| Route::Terminal(handle, OnTerminal::Session(cmd));
    match body {
        RequestBody::ListWorktrees(reply) => Route::Worktrees(reply),
        RequestBody::ListTerminals { worktree, status, reply } => {
            Route::Terminals { worktree, status, reply }
        }
        RequestBody::Open { open, reply } => Route::Open { open, reply },
        RequestBody::Attach { handle, size, mode, since_offset, lane, reply } => {
            session(handle, Cmd::Attach { reply, size, mode, since_offset, lane })
        }
        RequestBody::Pin { handle, cells, reply } => session(handle, Cmd::Pin { reply, cells }),
        RequestBody::Rename { handle, name, title, labels, reply } => {
            let rename = OnTerminal::Rename { name, title, labels, reply };
            Route::Terminal(handle, rename)
        }
        RequestBody::Signal { handle, signal, reply } => {
            session(handle, Cmd::Signal { reply, signal })
        }
        RequestBody::Close { handle, reply } => Route::Terminal(handle, OnTerminal::Close(reply)),
        RequestBody::Claim { handle, takeover, reason, reply } => {
            session(handle, Cmd::Claim { reply, takeover, reason })
        }
        RequestBody::Release { handle, reply } => session(handle, Cmd::Release { reply }),
        RequestBody::Renew { handle, reply } => session(handle, Cmd::Renew { reply }),
        RequestBody::Send { send, reply } => {
            let handle = send.handle.clone();
            session(handle, Cmd::Send { reply, send })
        }
        RequestBody::ReadScreen { handle, reply } => session(handle, Cmd::ReadScreen { reply }),
        RequestBody::ReadStream { handle, since, max_bytes, reply } => {
            session(handle, Cmd::ReadStream { reply, since, max_bytes })
        }
        RequestBody::Theme { theme, reply } => Route::Daemon(Whole::Theme(theme, reply)),
        RequestBody::ReadLog { handle, kind, from, max_bytes, reply } => {
            let read = OnTerminal::ReadLog { kind, from, max_bytes, reply };
            Route::Terminal(handle, read)
        }
        RequestBody::ReadScreenshot { handle, path, reply } => {
            Route::Terminal(handle, OnTerminal::ReadScreenshot { path, reply })
        }
        RequestBody::Diagnostics { log_bytes, reply } => {
            Route::Daemon(Whole::Diagnostics { log_bytes, reply })
        }
        RequestBody::Shutdown(reply) => Route::Daemon(Whole::Shutdown(reply)),
    }
}
