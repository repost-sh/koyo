//! A refusal: the daemon's `ProtocolError` as a status of gRPC's own code, which every client
//! reads, with the terminal tools' reason and what it names as its `Failure` detail.

use std::path::PathBuf;

use koyo_proto::term::v1 as pb;
use tonic::{Code, Status};

use super::text;
use crate::protocol::{ErrorCode, ErrorDetails, ProtocolError};
use crate::terminal::Handle;

/// `error` as a status.
pub fn refusal(error: &ProtocolError) -> Status {
    koyo_rpc::detail::status(category(error.code), error.message.clone(), &failure(error))
}

/// `error`, of something a client typed, as its attach stream says it.
pub fn typing_refused(error: &ProtocolError) -> pb::Refused {
    pb::Refused {
        message: error.message.clone(),
        failure: Some(failure(error)),
    }
}

/// What `error` names, as the wire says it.
fn failure(error: &ProtocolError) -> pb::Failure {
    let details = error.details.as_deref().map(|details| match details {
        ErrorDetails::Holder { holder } => pb::failure::Details::Holder(holder.into()),
        ErrorDetails::Existing { handle } => pb::failure::Details::Existing(handle.0.clone()),
        ErrorDetails::Terminals { handles } => pb::failure::Details::Terminals(pb::Handles {
            handles: handles.iter().map(|handle| handle.0.clone()).collect(),
        }),
        ErrorDetails::Worktrees { paths } => pb::failure::Details::Worktrees(pb::Paths {
            paths: paths.iter().map(|folder| text(folder)).collect(),
        }),
    });
    pb::Failure {
        code: wire(error.code).into(),
        retryable: error.retryable,
        details,
    }
}

/// What `status` refused, in the terminal tools' words: its `Failure` detail when it has one,
/// else what its code says.
pub fn refused(status: &Status) -> ProtocolError {
    match koyo_rpc::detail::of::<pb::Failure>(status) {
        Some(failure) => from_failure(status.message(), failure),
        None => ProtocolError::new(bare(status.code()), status.message()),
    }
}

/// What `failure` refused, saying `message`: a reason this side doesn't know is internal.
pub fn from_failure(message: impl Into<String>, failure: pb::Failure) -> ProtocolError {
    let details = failure.details.and_then(|details| match details {
        pb::failure::Details::Holder(holder) => holder
            .try_into()
            .ok()
            .map(|holder| ErrorDetails::Holder { holder }),
        pb::failure::Details::Existing(handle) => Some(ErrorDetails::Existing {
            handle: Handle(handle),
        }),
        pb::failure::Details::Terminals(handles) => Some(ErrorDetails::Terminals {
            handles: handles.handles.into_iter().map(Handle).collect(),
        }),
        pb::failure::Details::Worktrees(paths) => Some(ErrorDetails::Worktrees {
            paths: paths.paths.into_iter().map(PathBuf::from).collect(),
        }),
    });
    ProtocolError {
        code: code(failure.code).unwrap_or(ErrorCode::Internal),
        message: message.into(),
        retryable: failure.retryable,
        details: details.map(Box::new),
    }
}

/// The gRPC code a reason is of.
fn category(code: ErrorCode) -> Code {
    match code {
        ErrorCode::WorktreeRequired | ErrorCode::InvalidArgument => Code::InvalidArgument,
        ErrorCode::WorktreeNotFound | ErrorCode::TerminalNotFound => Code::NotFound,
        ErrorCode::NameTaken => Code::AlreadyExists,
        ErrorCode::AmbiguousWorktree
        | ErrorCode::AmbiguousTerminal
        | ErrorCode::PersonHasControl
        | ErrorCode::ControlTakenBy
        | ErrorCode::ControlRequired
        | ErrorCode::Exited
        | ErrorCode::ConfirmationRequired => Code::FailedPrecondition,
        ErrorCode::Timeout => Code::DeadlineExceeded,
        ErrorCode::ScopeDenied => Code::PermissionDenied,
        ErrorCode::AppNotRunning => Code::Unavailable,
        ErrorCode::Unsupported => Code::Unimplemented,
        ErrorCode::Internal => Code::Internal,
    }
}

/// The reason a status with no detail gives, by its code alone.
fn bare(code: Code) -> ErrorCode {
    match code {
        Code::InvalidArgument | Code::OutOfRange => ErrorCode::InvalidArgument,
        Code::NotFound => ErrorCode::TerminalNotFound,
        Code::DeadlineExceeded => ErrorCode::Timeout,
        Code::PermissionDenied | Code::Unauthenticated => ErrorCode::ScopeDenied,
        Code::Unimplemented => ErrorCode::Unsupported,
        _ => ErrorCode::Internal,
    }
}

fn wire(code: ErrorCode) -> pb::ErrorCode {
    match code {
        ErrorCode::WorktreeRequired => pb::ErrorCode::WorktreeRequired,
        ErrorCode::WorktreeNotFound => pb::ErrorCode::WorktreeNotFound,
        ErrorCode::AmbiguousWorktree => pb::ErrorCode::AmbiguousWorktree,
        ErrorCode::TerminalNotFound => pb::ErrorCode::TerminalNotFound,
        ErrorCode::AmbiguousTerminal => pb::ErrorCode::AmbiguousTerminal,
        ErrorCode::NameTaken => pb::ErrorCode::NameTaken,
        ErrorCode::PersonHasControl => pb::ErrorCode::PersonHasControl,
        ErrorCode::ControlTakenBy => pb::ErrorCode::ControlTakenBy,
        ErrorCode::ControlRequired => pb::ErrorCode::ControlRequired,
        ErrorCode::Exited => pb::ErrorCode::Exited,
        ErrorCode::Timeout => pb::ErrorCode::Timeout,
        ErrorCode::InvalidArgument => pb::ErrorCode::InvalidArgument,
        ErrorCode::ScopeDenied => pb::ErrorCode::ScopeDenied,
        ErrorCode::ConfirmationRequired => pb::ErrorCode::ConfirmationRequired,
        ErrorCode::AppNotRunning => pb::ErrorCode::AppNotRunning,
        ErrorCode::Unsupported => pb::ErrorCode::Unsupported,
        ErrorCode::Internal => pb::ErrorCode::Internal,
    }
}

/// A reason as the wire numbers it, when this side knows it.
fn code(number: i32) -> Option<ErrorCode> {
    Some(match pb::ErrorCode::try_from(number).ok()? {
        pb::ErrorCode::WorktreeRequired => ErrorCode::WorktreeRequired,
        pb::ErrorCode::WorktreeNotFound => ErrorCode::WorktreeNotFound,
        pb::ErrorCode::AmbiguousWorktree => ErrorCode::AmbiguousWorktree,
        pb::ErrorCode::TerminalNotFound => ErrorCode::TerminalNotFound,
        pb::ErrorCode::AmbiguousTerminal => ErrorCode::AmbiguousTerminal,
        pb::ErrorCode::NameTaken => ErrorCode::NameTaken,
        pb::ErrorCode::PersonHasControl => ErrorCode::PersonHasControl,
        pb::ErrorCode::ControlTakenBy => ErrorCode::ControlTakenBy,
        pb::ErrorCode::ControlRequired => ErrorCode::ControlRequired,
        pb::ErrorCode::Exited => ErrorCode::Exited,
        pb::ErrorCode::Timeout => ErrorCode::Timeout,
        pb::ErrorCode::InvalidArgument => ErrorCode::InvalidArgument,
        pb::ErrorCode::ScopeDenied => ErrorCode::ScopeDenied,
        pb::ErrorCode::ConfirmationRequired => ErrorCode::ConfirmationRequired,
        pb::ErrorCode::AppNotRunning => ErrorCode::AppNotRunning,
        pb::ErrorCode::Unsupported => ErrorCode::Unsupported,
        pb::ErrorCode::Internal => ErrorCode::Internal,
        pb::ErrorCode::Unspecified => return None,
    })
}
