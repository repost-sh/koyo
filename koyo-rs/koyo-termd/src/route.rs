//! What each request targets, in one match over every request: one terminal by its handle, a
//! place to open a terminal at, the terminals of a worktree, the worktrees, or the daemon as a
//! whole. The daemon resolves the target against the client's reach (`resolve`) before it carries
//! the request out, so a request can't be added without saying what it reaches.

use std::collections::BTreeSet;

use koyo_term_control::{Handle, LogFrom, LogKind, OpenRequest, RequestBody, Selector, Status, Theme};

use crate::session::{Cmd, Reply};

pub enum Route {
    /// One terminal, by its handle, and what's asked of it.
    Terminal(Handle, OnTerminal),
    /// A terminal found or made at its place.
    Open(OpenRequest),
    /// The terminals of the worktree a selector names, or of all the client reaches.
    Terminals {
        worktree: Option<Selector>,
        status: Option<Vec<Status>>,
    },
    /// The worktrees with terminals.
    Worktrees,
    /// The daemon as a whole.
    Daemon(Whole),
}

/// What's asked of one terminal.
pub enum OnTerminal {
    /// What its session does, the command made once the terminal is resolved, with the reply
    /// that answers it.
    Session(Box<dyn FnOnce(Reply) -> Cmd>),
    Rename {
        name: Option<String>,
        title: Option<String>,
        labels: Option<BTreeSet<String>>,
    },
    Close,
    ReadLog {
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
    },
    ReadScreenshot {
        path: String,
    },
}

/// What's asked of the daemon as a whole.
#[derive(Clone, Copy)]
pub enum Whole {
    Theme(Theme),
    Diagnostics { log_bytes: u32 },
    Shutdown,
}

/// What `body` targets.
pub fn route(body: RequestBody) -> Route {
    let session = |handle, cmd: Box<dyn FnOnce(Reply) -> Cmd>| {
        Route::Terminal(handle, OnTerminal::Session(cmd))
    };
    match body {
        RequestBody::ListWorktrees => Route::Worktrees,
        RequestBody::ListTerminals { worktree, status } => Route::Terminals { worktree, status },
        RequestBody::Open(open) => Route::Open(open),
        RequestBody::Attach {
            handle,
            size,
            mode,
            since_offset,
        } => session(
            handle,
            Box::new(move |reply| Cmd::Attach {
                reply,
                size,
                mode,
                since_offset,
            }),
        ),
        RequestBody::Detach { handle } => {
            session(handle, Box::new(|reply| Cmd::Detach { reply }))
        }
        RequestBody::Resize { handle, size } => {
            session(handle, Box::new(move |reply| Cmd::Resize { reply, size }))
        }
        RequestBody::Pin { handle, cells } => {
            session(handle, Box::new(move |reply| Cmd::Pin { reply, cells }))
        }
        RequestBody::Rename {
            handle,
            name,
            title,
            labels,
        } => {
            let rename = OnTerminal::Rename { name, title, labels };
            Route::Terminal(handle, rename)
        }
        RequestBody::Signal { handle, signal } => {
            session(handle, Box::new(move |reply| Cmd::Signal { reply, signal }))
        }
        RequestBody::Close { handle, force: _ } => Route::Terminal(handle, OnTerminal::Close),
        RequestBody::Claim {
            handle,
            takeover,
            reason,
        } => session(
            handle,
            Box::new(move |reply| Cmd::Claim {
                reply,
                takeover,
                reason,
            }),
        ),
        RequestBody::Release { handle } => {
            session(handle, Box::new(|reply| Cmd::Release { reply }))
        }
        RequestBody::Renew { handle } => session(handle, Box::new(|reply| Cmd::Renew { reply })),
        RequestBody::Send(send) => {
            let handle = send.handle.clone();
            session(handle, Box::new(move |reply| Cmd::Send { reply, send }))
        }
        RequestBody::ReadScreen { handle } => {
            session(handle, Box::new(|reply| Cmd::ReadScreen { reply }))
        }
        RequestBody::ReadStream {
            handle,
            since,
            max_bytes,
        } => session(
            handle,
            Box::new(move |reply| Cmd::ReadStream {
                reply,
                since,
                max_bytes,
            }),
        ),
        RequestBody::Theme(theme) => Route::Daemon(Whole::Theme(theme)),
        RequestBody::ReadLog {
            handle,
            kind,
            from,
            max_bytes,
        } => {
            let read = OnTerminal::ReadLog { kind, from, max_bytes };
            Route::Terminal(handle, read)
        }
        RequestBody::ReadScreenshot { handle, path } => {
            Route::Terminal(handle, OnTerminal::ReadScreenshot { path })
        }
        RequestBody::Diagnostics { log_bytes } => Route::Daemon(Whole::Diagnostics { log_bytes }),
        RequestBody::Shutdown => Route::Daemon(Whole::Shutdown),
    }
}
