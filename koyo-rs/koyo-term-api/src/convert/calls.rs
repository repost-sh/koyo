//! What a call says and what it answers, beyond the records.

use std::path::PathBuf;

use koyo_proto::term::v1 as pb;

use super::records::{account, status};
use super::{Invalid, cells, required, text};
use crate::log::LogRead;
use crate::protocol::{
    AttachMode, Diagnostics, IfExists, LogFrom, Naming, OpenRequest, Place, Program, ScreenCursor,
    ScreenRead, SendRequest, Signal, StreamRead,
};
use crate::terminal::Handle;

impl From<&OpenRequest> for pb::OpenRequest {
    fn from(open: &OpenRequest) -> Self {
        let place = match &open.place {
            Place::Worktree { selector, cwd } => pb::place::Kind::Worktree(pb::WorktreePlace {
                selector: Some(selector.into()),
                cwd: cwd.as_deref().map(text),
            }),
            Place::NoWorktree { cwd } => pb::place::Kind::NoWorktree(text(cwd)),
        };
        let name = match &open.name {
            Naming::Exactly(name) => pb::naming::Kind::Exactly(name.clone()),
            Naming::After(name) => pb::naming::Kind::After(name.clone()),
            Naming::Shell => pb::naming::Kind::Shell(pb::Shell {}),
        };
        let if_exists = match open.if_exists {
            IfExists::Attach => pb::IfExists::Attach,
            IfExists::Error => pb::IfExists::Error,
        };
        pb::OpenRequest {
            place: Some(pb::Place { kind: Some(place) }),
            name: Some(pb::Naming { kind: Some(name) }),
            program: open.program.as_ref().map(Into::into),
            env: open.env.clone().into_iter().collect(),
            account: pb::Account::from(open.account).into(),
            size: open.size.map(Into::into),
            labels: open.labels.iter().cloned().collect(),
            if_exists: if_exists.into(),
            respawn: open.respawn,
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
        let name = match required(required(open.name, "name")?.kind, "name")? {
            pb::naming::Kind::Exactly(name) => Naming::Exactly(name),
            pb::naming::Kind::After(name) => Naming::After(name),
            pb::naming::Kind::Shell(_) => Naming::Shell,
        };
        let if_exists = match pb::IfExists::try_from(open.if_exists) {
            Ok(pb::IfExists::Error) => IfExists::Error,
            Ok(pb::IfExists::Attach | pb::IfExists::Unspecified) | Err(_) => IfExists::Attach,
        };
        Ok(OpenRequest {
            place,
            name,
            program: open.program.map(TryInto::try_into).transpose()?,
            env: open.env.into_iter().collect(),
            account: account(open.account),
            size: open.size.map(TryInto::try_into).transpose()?,
            labels: open.labels.into_iter().collect(),
            if_exists,
            respawn: open.respawn,
        })
    }
}

impl From<&Program> for pb::Program {
    fn from(program: &Program) -> Self {
        use pb::program::Kind;
        let kind = match program {
            Program::Shell => Kind::Shell(pb::Shell {}),
            Program::Line(line) => Kind::Line(line.clone()),
            Program::Argv { program, args } => Kind::Argv(pb::Argv {
                program: program.clone(),
                args: args.clone(),
            }),
            Program::Chat(chat) => Kind::Chat(chat.into()),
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
            Kind::Argv(argv) => Program::Argv {
                program: argv.program,
                args: argv.args,
            },
            Kind::Chat(chat) => Program::Chat(chat.into()),
        })
    }
}

impl From<AttachMode> for pb::AttachMode {
    fn from(mode: AttachMode) -> Self {
        match mode {
            AttachMode::Control => pb::AttachMode::Control,
            AttachMode::Observe => pb::AttachMode::Observe,
        }
    }
}

/// How a client attaches, as the wire numbers it.
pub fn attach_mode(number: i32) -> Result<AttachMode, Invalid> {
    match pb::AttachMode::try_from(number) {
        Ok(pb::AttachMode::Control) => Ok(AttachMode::Control),
        Ok(pb::AttachMode::Observe) => Ok(AttachMode::Observe),
        Ok(pb::AttachMode::Unspecified) | Err(_) => Err(Invalid(format!("no mode {number}"))),
    }
}

impl From<Signal> for pb::Signal {
    fn from(signal: Signal) -> Self {
        match signal {
            Signal::Int => pb::Signal::Int,
            Signal::Term => pb::Signal::Term,
            Signal::Hup => pb::Signal::Hup,
            Signal::Kill => pb::Signal::Kill,
            Signal::Tstp => pb::Signal::Tstp,
            Signal::Cont => pb::Signal::Cont,
        }
    }
}

/// A signal, as the wire numbers it.
pub fn signal(number: i32) -> Result<Signal, Invalid> {
    match pb::Signal::try_from(number) {
        Ok(pb::Signal::Int) => Ok(Signal::Int),
        Ok(pb::Signal::Term) => Ok(Signal::Term),
        Ok(pb::Signal::Hup) => Ok(Signal::Hup),
        Ok(pb::Signal::Kill) => Ok(Signal::Kill),
        Ok(pb::Signal::Tstp) => Ok(Signal::Tstp),
        Ok(pb::Signal::Cont) => Ok(Signal::Cont),
        Ok(pb::Signal::Unspecified) | Err(_) => Err(Invalid(format!("no signal {number}"))),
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
            interrupt: send.interrupt,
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
            interrupt: send.interrupt,
        }
    }
}

impl From<ScreenRead> for pb::ReadScreenResponse {
    fn from(screen: ScreenRead) -> Self {
        pb::ReadScreenResponse {
            name: screen.name,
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
            name: screen.name,
            title: screen.title,
            cols: cells(screen.cols, "cols")?,
            rows: cells(screen.rows, "rows")?,
            alt_screen: screen.alt_screen,
            mouse: screen.mouse,
            cursor,
            frame: screen.frame,
            status: status(screen.status),
            lines: screen.lines,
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

impl From<Diagnostics> for pb::GetDiagnosticsResponse {
    fn from(diagnostics: Diagnostics) -> Self {
        pb::GetDiagnosticsResponse {
            release: diagnostics.release,
            daemon_version: diagnostics.daemon_version,
            pid: diagnostics.pid,
            started_ms: diagnostics.started_ms,
            sessions: diagnostics.sessions,
            terminals: diagnostics.terminals,
            environment_error: diagnostics.environment_error,
            log: diagnostics.log,
        }
    }
}

impl From<pb::GetDiagnosticsResponse> for Diagnostics {
    fn from(diagnostics: pb::GetDiagnosticsResponse) -> Self {
        Diagnostics {
            release: diagnostics.release,
            daemon_version: diagnostics.daemon_version,
            pid: diagnostics.pid,
            started_ms: diagnostics.started_ms,
            sessions: diagnostics.sessions,
            terminals: diagnostics.terminals,
            environment_error: diagnostics.environment_error,
            log: diagnostics.log,
        }
    }
}
