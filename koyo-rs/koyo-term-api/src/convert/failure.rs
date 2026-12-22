//! A refusal: the daemon's `ProtocolError` as a status of gRPC's own code, which every client
//! reads, with the terminal tools' reason and what it names as its `Failure` detail.

use std::path::PathBuf;

use koyo_proto::term::v1 as pb;
use tonic::{Code, Status};

use super::text;
use crate::protocol::{ErrorCode, ErrorDetails, ProtocolError};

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
        ErrorCode::AmbiguousWorktree
        | ErrorCode::PersonHasControl
        | ErrorCode::ControlRequired
        | ErrorCode::Exited
        | ErrorCode::RequestConflict => Code::FailedPrecondition,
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
        ErrorCode::PersonHasControl => pb::ErrorCode::PersonHasControl,
        ErrorCode::ControlRequired => pb::ErrorCode::ControlRequired,
        ErrorCode::Exited => pb::ErrorCode::Exited,
        ErrorCode::Timeout => pb::ErrorCode::Timeout,
        ErrorCode::InvalidArgument => pb::ErrorCode::InvalidArgument,
        ErrorCode::ScopeDenied => pb::ErrorCode::ScopeDenied,
        ErrorCode::RequestConflict => pb::ErrorCode::RequestConflict,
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
        pb::ErrorCode::PersonHasControl => ErrorCode::PersonHasControl,
        pb::ErrorCode::ControlRequired => ErrorCode::ControlRequired,
        pb::ErrorCode::Exited => ErrorCode::Exited,
        pb::ErrorCode::Timeout => ErrorCode::Timeout,
        pb::ErrorCode::InvalidArgument => ErrorCode::InvalidArgument,
        pb::ErrorCode::ScopeDenied => ErrorCode::ScopeDenied,
        pb::ErrorCode::RequestConflict => ErrorCode::RequestConflict,
        pb::ErrorCode::AppNotRunning => ErrorCode::AppNotRunning,
        pb::ErrorCode::Unsupported => ErrorCode::Unsupported,
        pb::ErrorCode::Internal => ErrorCode::Internal,
        pb::ErrorCode::Unspecified => return None,
    })
}
