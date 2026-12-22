//! What a call says and what it answers, beyond the records.

use std::path::PathBuf;

use koyo_proto::term::v1 as pb;

use super::records::{account, status};
use super::{Invalid, cells, required, text};
use crate::log::LogRead;
use crate::protocol::{
    FoundTerminal, LogFrom, OpenRequest, Place, Program, ScreenCursor, ScreenRead, SendRequest,
    StreamRead,
};
use crate::terminal::CloseAfterExit;
use crate::ulid::Handle;

impl From<&OpenRequest> for pb::OpenRequest {
    fn from(open: &OpenRequest) -> Self {
        let place = match &open.place {
            Place::Worktree { selector, cwd } => pb::place::Kind::Worktree(pb::WorktreePlace {
                selector: Some(selector.into()),
                cwd: cwd.as_deref().map(text),
            }),
            Place::NoWorktree { cwd } => pb::place::Kind::NoWorktree(text(cwd)),
        };
        pb::OpenRequest {
            place: Some(pb::Place { kind: Some(place) }),
            program: open.program.as_ref().map(Into::into),
            env: open.env.clone().into_iter().collect(),
            account: pb::Account::from(open.account).into(),
            size: open.size.map(Into::into),
            close_after_exit: open.close_after_exit.into(),
        }
    }
}

impl TryFrom<pb::OpenRequest> for OpenRequest {
    type Error = Invalid;

    fn try_from(open: pb::OpenRequest) -> Result<Self, Invalid> {
        let place = match required(required(open.place, "place")?.kind, "place")? {
            pb::place::Kind::Worktree(worktree) => Place::Worktree {
                selector: required(worktree.selector, "selector")?.try_into()?,
                cwd: worktree.cwd.map(PathBuf::from),
            },
            pb::place::Kind::NoWorktree(cwd) => Place::NoWorktree { cwd: PathBuf::from(cwd) },
        };
        Ok(OpenRequest {
            place,
            program: open.program.map(TryInto::try_into).transpose()?,
            env: open.env.into_iter().collect(),
            account: account(open.account),
            size: open.size.map(TryInto::try_into).transpose()?,
            close_after_exit: open.close_after_exit.into(),
        })
    }
}

impl From<&Program> for pb::Program {
    fn from(program: &Program) -> Self {
        use pb::program::Kind;
        let kind = match program {
            Program::Shell => Kind::Shell(pb::Shell {}),
            Program::Line(line) => Kind::Line(line.clone()),
            Program::Typed(line) => Kind::Typed(line.clone()),
            Program::Argv { program, args } => Kind::Argv(pb::Argv {
                program: program.clone(),
                args: args.clone(),
            }),
            Program::Chat(chat) => Kind::Chat(chat.into()),
            Program::Process { process, line } => Kind::Process(pb::Process {
                process: process.clone(),
                line: line.clone(),
            }),
        };
        pb::Program { kind: Some(kind) }
    }
}

impl TryFrom<pb::Program> for Program {
    type Error = Invalid;

    fn try_from(program: pb::Program) -> Result<Self, Invalid> {
        use pb::program::Kind;
        Ok(match required(program.kind, "program")? {
            Kind::Shell(_) => Program::Shell,
            Kind::Line(line) => Program::Line(line),
            Kind::Typed(line) => Program::Typed(line),
            Kind::Argv(argv) => Program::Argv {
                program: argv.program,
                args: argv.args,
            },
            Kind::Chat(chat) => Program::Chat(chat.into()),
            Kind::Process(process) => Program::Process {
                process: process.process,
                line: process.line,
            },
        })
    }
}

/// That a view attaches as the wire numbers it, in control, as every view does: a client that
/// asks to only watch, as one of a build before did, is refused.
pub fn attach_mode(number: i32) -> Result<(), Invalid> {
    match pb::AttachMode::try_from(number) {
        Ok(pb::AttachMode::Control) => Ok(()),
        Ok(pb::AttachMode::Unspecified) | Err(_) => Err(Invalid(format!(
            "no mode {number}: a view attaches in control"
        ))),
    }
}

/// When the daemon closes a terminal once its program ended, as the wire says it: none, never.
impl From<CloseAfterExit> for Option<pb::CloseAfterExit> {
    fn from(close: CloseAfterExit) -> Self {
        match close {
            CloseAfterExit::Never => None,
            CloseAfterExit::After(after) => Some(pb::CloseAfterExit {
                after_ms: u64::try_from(after.as_millis()).unwrap_or(u64::MAX),
            }),
        }
    }
}

impl From<Option<pb::CloseAfterExit>> for CloseAfterExit {
    fn from(close: Option<pb::CloseAfterExit>) -> Self {
        close.map_or(CloseAfterExit::Never, |close| {
            CloseAfterExit::After(std::time::Duration::from_millis(close.after_ms))
        })
    }
}

impl From<&SendRequest> for pb::SendRequest {
    fn from(send: &SendRequest) -> Self {
        pb::SendRequest {
            handle: send.handle.0.clone(),
            text: send.text.clone(),
            paste: send.paste.clone(),
            keys: send.keys.clone(),
            enter: send.enter,
        }
    }
}

impl From<pb::SendRequest> for SendRequest {
    fn from(send: pb::SendRequest) -> Self {
        SendRequest {
            handle: Handle(send.handle),
            text: send.text,
            paste: send.paste,
            keys: send.keys,
            enter: send.enter,
        }
    }
}

impl From<FoundTerminal> for pb::GetTerminalResponse {
    fn from(found: FoundTerminal) -> Self {
        pb::GetTerminalResponse {
            terminal: Some(found.summary.into()),
            closed_ms: found.closed_ms,
        }
    }
}

impl TryFrom<pb::GetTerminalResponse> for FoundTerminal {
    type Error = Invalid;

    fn try_from(found: pb::GetTerminalResponse) -> Result<Self, Invalid> {
        Ok(FoundTerminal {
            summary: required(found.terminal, "terminal")?.try_into()?,
            closed_ms: found.closed_ms,
        })
    }
}

impl From<ScreenRead> for pb::ReadScreenResponse {
    fn from(screen: ScreenRead) -> Self {
        pb::ReadScreenResponse {
            title: screen.title,
            cols: screen.cols.into(),
            rows: screen.rows.into(),
            alt_screen: screen.alt_screen,
            mouse: screen.mouse,
            cursor: screen.cursor.map(|cursor| pb::Cursor {
                row: cursor.row.into(),
                col: cursor.col.into(),
                visible: cursor.visible,
            }),
            frame: screen.frame,
            status: pb::Status::from(screen.status).into(),
            lines: screen.lines,
            exit: screen.exit.map(Into::into),
            closed_ms: screen.closed_ms,
        }
    }
}

impl TryFrom<pb::ReadScreenResponse> for ScreenRead {
    type Error = Invalid;

    fn try_from(screen: pb::ReadScreenResponse) -> Result<Self, Invalid> {
        let cursor = match screen.cursor {
            Some(cursor) => Some(ScreenCursor {
                row: cells(cursor.row, "row")?,
                col: cells(cursor.col, "col")?,
                visible: cursor.visible,
            }),
            None => None,
        };
        Ok(ScreenRead {
            title: screen.title,
            cols: cells(screen.cols, "cols")?,
            rows: cells(screen.rows, "rows")?,
            alt_screen: screen.alt_screen,
            mouse: screen.mouse,
            cursor,
            frame: screen.frame,
            status: status(screen.status),
            lines: screen.lines,
            exit: screen.exit.map(Into::into),
            closed_ms: screen.closed_ms,
        })
    }
}

impl From<StreamRead> for pb::ReadStreamResponse {
    fn from(read: StreamRead) -> Self {
        pb::ReadStreamResponse {
            text: read.text,
            next: read.next,
            oldest: read.oldest,
            truncated: read.truncated,
        }
    }
}

impl From<pb::ReadStreamResponse> for StreamRead {
    fn from(read: pb::ReadStreamResponse) -> Self {
        StreamRead {
            text: read.text,
            next: read.next,
            oldest: read.oldest,
            truncated: read.truncated,
        }
    }
}

/// A pin's columns and rows, which a terminal keeps in 16 bits.
pub fn pin_cells(pin: pb::Cells) -> Result<(u16, u16), Invalid> {
    Ok((cells(pin.cols, "cols")?, cells(pin.rows, "rows")?))
}

/// Where a log read starts, as a request names it.
pub fn log_from(from: Option<pb::read_log_request::From>) -> Result<LogFrom, Invalid> {
    match required(from, "from")? {
        pb::read_log_request::From::Tail(bytes) => Ok(LogFrom::Tail(bytes)),
        pb::read_log_request::From::Offset(offset) => Ok(LogFrom::Offset(offset)),
    }
}

impl From<LogFrom> for pb::read_log_request::From {
    fn from(from: LogFrom) -> Self {
        match from {
            LogFrom::Tail(bytes) => pb::read_log_request::From::Tail(bytes),
            LogFrom::Offset(offset) => pb::read_log_request::From::Offset(offset),
        }
    }
}

impl From<LogRead> for pb::ReadLogResponse {
    fn from(read: LogRead) -> Self {
        pb::ReadLogResponse {
            lines: read.lines,
            next: read.next,
            rotated: read.rotated,
            end: read.end,
        }
    }
}

impl From<pb::ReadLogResponse> for LogRead {
    fn from(read: pb::ReadLogResponse) -> Self {
        LogRead {
            lines: read.lines,
            next: read.next,
            rotated: read.rotated,
            end: read.end,
        }
    }
}
