//! What each request targets, in one match over every request: one terminal by its handle, a
//! place to open a terminal at, the terminals of a worktree, or the daemon as a whole. The daemon resolves the target against the client's reach (`resolve`) before it carries
//! the request out, so a request can't be added without saying what it reaches.

use koyo_term_control::{
    CloseAfterExit, FoundTerminal, Handle, LogFrom, LogKind, LogRead, OpenRequest, Program,
    Selector, TerminalRecord, TerminalSummary, Theme,
};

use crate::request::{Reply, RequestBody};
use crate::session::Cmd;

pub enum Route {
    /// One terminal, by its handle, and what's asked of it.
    Terminal(Handle, OnTerminal),
    /// A terminal made at its place, or the chat's or the process's found there.
    Open {
        open: OpenRequest,
        reply: Reply<TerminalRecord>,
    },
    /// The terminals of the worktree a selector names, or of all the client reaches.
    Terminals {
        worktree: Option<Selector>,
        reply: Reply<Vec<TerminalSummary>>,
    },
    /// The daemon as a whole.
    Daemon(Whole),
}

/// What's asked of one terminal.
pub enum OnTerminal {
    /// What the daemon has of it.
    Get(Reply<FoundTerminal>),
    /// What its session does, once the terminal is resolved; the command answers the call.
    Session(Cmd),
    /// Run again once its program ended.
    Respawn {
        program: Option<Program>,
        close_after_exit: CloseAfterExit,
        reply: Reply<TerminalRecord>,
    },
    Close(Reply<()>),
    ReadLog {
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
        reply: Reply<LogRead>,
    },
}

/// What's asked of the daemon as a whole.
pub enum Whole {
    Theme(Theme, Reply<()>),
    Shutdown(Reply<()>),
}

/// What `body` targets.
pub fn route(body: RequestBody) -> Route {
    let session = |handle, cmd| Route::Terminal(handle, OnTerminal::Session(cmd));
    match body {
        RequestBody::ListTerminals { worktree, reply } => Route::Terminals { worktree, reply },
        RequestBody::GetTerminal { handle, reply } => {
            Route::Terminal(handle, OnTerminal::Get(reply))
        }
        RequestBody::Open { open, reply } => Route::Open { open, reply },
        RequestBody::Respawn {
            handle,
            program,
            close_after_exit,
            reply,
        } => Route::Terminal(
            handle,
            OnTerminal::Respawn {
                program,
                close_after_exit,
                reply,
            },
        ),
        RequestBody::Attach {
            handle,
            options,
            lane,
            reply,
        } => session(
            handle,
            Cmd::Attach {
                reply,
                options,
                lane,
            },
        ),
        RequestBody::Pin {
            handle,
            cells,
            reply,
        } => session(handle, Cmd::Pin { reply, cells }),
        RequestBody::Wait { wait, reply } => {
            let handle = wait.handle.clone();
            session(handle, Cmd::Wait { reply, wait })
        }
        RequestBody::Close { handle, reply } => Route::Terminal(handle, OnTerminal::Close(reply)),
        RequestBody::Claim { handle, reply } => session(handle, Cmd::Claim { reply }),
        RequestBody::Release { handle, reply } => session(handle, Cmd::Release { reply }),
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
        RequestBody::Shutdown(reply) => Route::Daemon(Whole::Shutdown(reply)),
    }
}
