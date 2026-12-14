//! A refusal: the service's [`Failure`] as a status of gRPC's own code, which every client reads,
//! with its code as the `Failure` detail, and the base a worktree in Cloud was refused for when
//! it has no environment, which the client words itself.

use koyo_proto::workspace::v1 as pb;
use tonic::Status;

use crate::failure::{Code, Failure};

/// `failure` as a status.
pub fn refusal(failure: &Failure) -> Status {
    let detail = pb::Failure {
        code: wire(failure.code).into(),
        no_environment: failure.no_environment.clone().map(Into::into),
    };
    koyo_rpc::detail::status(category(failure.code), failure.message.clone(), &detail)
}

/// What `status` refused: a worktree in Cloud from a base with no environment, when its
/// `Failure` detail names one; else the code it names, when it has one this side knows, else
/// what its gRPC code says.
pub fn refused(status: &Status) -> Failure {
    let detail = koyo_rpc::detail::of::<pb::Failure>(status);
    let no_environment = detail.as_ref().and_then(|failure| failure.no_environment.clone());
    if let Some(base) = no_environment {
        return Failure::no_environment(base.into());
    }
    let named = detail.map(|failure| code(failure.code));
    let code = named.unwrap_or_else(|| Some(bare(status.code())));
    Failure::new(code.unwrap_or(Code::Internal), status.message())
}

/// The gRPC code a failure is of.
fn category(code: Code) -> tonic::Code {
    match code {
        Code::Git | Code::Refused | Code::Moving => tonic::Code::FailedPrecondition,
        Code::NotFound => tonic::Code::NotFound,
        Code::Invalid => tonic::Code::InvalidArgument,
        Code::Internal => tonic::Code::Internal,
    }
}

/// The failure a status with no detail is, by its code alone.
fn bare(code: tonic::Code) -> Code {
    match code {
        tonic::Code::NotFound => Code::NotFound,
        tonic::Code::InvalidArgument | tonic::Code::OutOfRange => Code::Invalid,
        tonic::Code::FailedPrecondition => Code::Refused,
        _ => Code::Internal,
    }
}

fn wire(code: Code) -> pb::failure::Code {
    match code {
        Code::Git => pb::failure::Code::Git,
        Code::NotFound => pb::failure::Code::NotFound,
        Code::Invalid => pb::failure::Code::Invalid,
        Code::Refused => pb::failure::Code::Refused,
        Code::Moving => pb::failure::Code::Moving,
        Code::Internal => pb::failure::Code::Internal,
    }
}

/// A failure's code as the wire numbers it, when this side knows it.
fn code(number: i32) -> Option<Code> {
    Some(match pb::failure::Code::try_from(number).ok()? {
        pb::failure::Code::Git => Code::Git,
        pb::failure::Code::NotFound => Code::NotFound,
        pb::failure::Code::Invalid => Code::Invalid,
        pb::failure::Code::Refused => Code::Refused,
        pb::failure::Code::Moving => Code::Moving,
        pb::failure::Code::Internal => Code::Internal,
        pb::failure::Code::Unspecified => return None,
    })
}
