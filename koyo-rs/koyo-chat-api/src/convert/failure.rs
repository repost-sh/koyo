//! A refusal: the host's [`Failure`] as a status of gRPC's own code, which every client reads,
//! with its code and whether asking again may go otherwise as the `Failure` detail.

use koyo_proto::chat::v1 as pb;
use tonic::Status;

use crate::failure::{Code, Failure};

/// `failure` as a status, as a stand-in host refuses a call.
pub fn refusal(failure: &Failure) -> Status {
    let detail = pb::Failure {
        code: wire(failure.code).into(),
        retryable: failure.retryable,
    };
    koyo_rpc::detail::status(category(failure.code), failure.message.clone(), &detail)
}

/// What `status` refused: the code its `Failure` detail names, when it has one this side knows,
/// else what its gRPC code says.
pub fn refused(status: &Status) -> Failure {
    let detail = koyo_rpc::detail::of::<pb::Failure>(status);
    let retryable = detail.as_ref().is_some_and(|failure| failure.retryable);
    let named = detail.and_then(|failure| code(failure.code));
    Failure {
        code: named.unwrap_or_else(|| bare(status.code())),
        message: status.message().to_owned(),
        retryable,
    }
}

/// The gRPC code a refusal is of.
fn category(code: Code) -> tonic::Code {
    match code {
        Code::BadRequest => tonic::Code::InvalidArgument,
        Code::ThreadNotFound | Code::RunNotFound | Code::RequestNotFound | Code::NotFound => {
            tonic::Code::NotFound
        }
        Code::Conflict => tonic::Code::AlreadyExists,
        Code::ProviderUnavailable | Code::AppNotRunning => tonic::Code::FailedPrecondition,
        Code::NotAllowed => tonic::Code::PermissionDenied,
        Code::Internal => tonic::Code::Internal,
    }
}

/// The refusal a status with no detail is, by its code alone.
fn bare(code: tonic::Code) -> Code {
    match code {
        tonic::Code::InvalidArgument | tonic::Code::OutOfRange => Code::BadRequest,
        tonic::Code::NotFound => Code::NotFound,
        tonic::Code::AlreadyExists => Code::Conflict,
        tonic::Code::PermissionDenied | tonic::Code::Unauthenticated => Code::NotAllowed,
        _ => Code::Internal,
    }
}

fn wire(code: Code) -> pb::failure::Code {
    match code {
        Code::BadRequest => pb::failure::Code::BadRequest,
        Code::ThreadNotFound => pb::failure::Code::ThreadNotFound,
        Code::RunNotFound => pb::failure::Code::RunNotFound,
        Code::RequestNotFound => pb::failure::Code::RequestNotFound,
        Code::NotFound => pb::failure::Code::NotFound,
        Code::Conflict => pb::failure::Code::Conflict,
        Code::ProviderUnavailable => pb::failure::Code::ProviderUnavailable,
        Code::AppNotRunning => pb::failure::Code::AppNotRunning,
        Code::NotAllowed => pb::failure::Code::NotAllowed,
        Code::Internal => pb::failure::Code::Internal,
    }
}

/// A refusal's code as the wire numbers it, when this side knows it.
fn code(number: i32) -> Option<Code> {
    Some(match pb::failure::Code::try_from(number).ok()? {
        pb::failure::Code::BadRequest => Code::BadRequest,
        pb::failure::Code::ThreadNotFound => Code::ThreadNotFound,
        pb::failure::Code::RunNotFound => Code::RunNotFound,
        pb::failure::Code::RequestNotFound => Code::RequestNotFound,
        pb::failure::Code::NotFound => Code::NotFound,
        pb::failure::Code::Conflict => Code::Conflict,
        pb::failure::Code::ProviderUnavailable => Code::ProviderUnavailable,
        pb::failure::Code::AppNotRunning => Code::AppNotRunning,
        pb::failure::Code::NotAllowed => Code::NotAllowed,
        pb::failure::Code::Internal => Code::Internal,
        pb::failure::Code::Unspecified => return None,
    })
}
