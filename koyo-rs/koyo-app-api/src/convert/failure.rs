//! A refusal: a [`ControlError`] as a status of gRPC's own code, which every client reads, with
//! its code, whether to try again and what the code alone doesn't say as the `Failure` detail;
//! and back, as the [`CallError`] a client has. A refusal of the gateway a call went through,
//! with its own `Failure` (`koyo.pool.v1`), is the app it couldn't reach: none on that host, no
//! window acting for a Cloud chat, the host out of reach. A status with no `Failure` is the
//! call's end itself: the deadline passing, the connection going, the app going away before it
//! answered, or a call the app lacks, the app being another build.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{caused_by, timed_out};
use tonic::{Code, Status};

use crate::convert::enumerated;
use crate::{CallError, ControlError, Details, ErrorCode, Scope};

/// `error` as a status.
pub fn refusal(error: &ControlError) -> Status {
    let detail = pb::Failure {
        code: i32::from(pb::ErrorCode::from(error.code)),
        retryable: error.retryable,
        details: error.details.clone().map(wire),
    };
    koyo_rpc::detail::status(category(error.code), error.message.clone(), &detail)
}

/// What a call that ended with `status` failed for: the app's refusal when it carries its
/// `Failure`; the app out of reach, in the words of the gateway the call went through, when it
/// carries the gateway's; else the deadline passing, the app going away before it answered, or
/// the app lacking the call.
pub fn refused(status: &Status) -> CallError {
    if let Some(failure) = koyo_rpc::detail::of::<pb::Failure>(status) {
        return said(status, failure).into();
    }
    if koyo_rpc::detail::of::<koyo_proto::pool::v1::Failure>(status).is_some() {
        return CallError::AppNotRunning {
            message: status.message().to_owned(),
        };
    }
    if timed_out(status) {
        return ControlError::timeout(
            "Koyo didn't answer in time; the call may or may not have taken effect.",
        )
        .into();
    }
    if caused_by::<tonic::transport::Error>(status) {
        return CallError::connection_lost();
    }
    match status.code() {
        Code::Unimplemented => CallError::OtherBuild,
        Code::Unavailable | Code::Cancelled => CallError::connection_lost(),
        Code::InvalidArgument => ControlError::invalid_input(status.message()).into(),
        _ => ControlError::internal(status.message()).into(),
    }
}

/// The refusal `failure` says, in `status`'s words.
fn said(status: &Status, failure: pb::Failure) -> ControlError {
    let code = enumerated::<pb::ErrorCode, ErrorCode>(failure.code, "a refusal's code");
    let details = failure.details.map(read).transpose();
    match (code, details) {
        (Ok(code), Ok(details)) => ControlError {
            code,
            message: status.message().to_owned(),
            retryable: failure.retryable,
            details,
        },
        (Err(invalid), _) | (_, Err(invalid)) => ControlError::internal(format!(
            "Koyo refused the call in a way this client can't read ({invalid}): {}",
            status.message()
        )),
    }
}

/// The gRPC code a refusal of `code` is of.
fn category(code: ErrorCode) -> Code {
    use ErrorCode as E;
    match code {
        E::InvalidInput | E::Ambiguous => Code::InvalidArgument,
        E::NotFound | E::TerminalNotFound => Code::NotFound,
        E::ScopeDenied | E::ConsentRequired => Code::PermissionDenied,
        E::UserDeclined => Code::Aborted,
        E::RequestConflict => Code::AlreadyExists,
        E::ControlDisabled
        | E::ChatAtWork
        | E::PersonHasControl
        | E::ControlRequired
        | E::DeviceNeedsPerson
        | E::GitFailed => Code::FailedPrecondition,
        E::BrowserUnavailable | E::DesktopUnavailable | E::DeviceUnavailable => Code::Unavailable,
        E::Timeout => Code::DeadlineExceeded,
        E::Unsupported => Code::Unimplemented,
        E::Internal => Code::Internal,
    }
}

/// `details` as the wire carries them.
fn wire(details: Details) -> pb::failure::Details {
    match details {
        Details::Candidates { candidates } => {
            pb::failure::Details::Candidates(pb::Strings { values: candidates })
        }
        Details::Scope { scope } => pb::failure::Details::Scope(i32::from(pb::Scope::from(scope))),
        Details::Chats { chats } => pb::failure::Details::Chats(pb::Strings { values: chats }),
        Details::Loss { changes, unmerged } => {
            pb::failure::Details::Loss(pb::Loss { changes, unmerged })
        }
        Details::Dialog { dialog } => pb::failure::Details::Dialog(dialog.into()),
    }
}

/// The details the wire's `details` carry.
fn read(details: pb::failure::Details) -> Result<Details, koyo_rpc::call::Invalid> {
    Ok(match details {
        pb::failure::Details::Candidates(candidates) => Details::Candidates {
            candidates: candidates.values,
        },
        pb::failure::Details::Scope(scope) => Details::Scope {
            scope: enumerated::<pb::Scope, Scope>(scope, "the scope a grant lacks")?,
        },
        pb::failure::Details::Chats(chats) => Details::Chats {
            chats: chats.values,
        },
        pb::failure::Details::Loss(loss) => Details::Loss {
            changes: loss.changes,
            unmerged: loss.unmerged,
        },
        pb::failure::Details::Dialog(dialog) => Details::Dialog {
            dialog: dialog.try_into()?,
        },
    })
}
