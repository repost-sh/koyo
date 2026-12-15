//! A refusal: a gateway's [`Failure`] as a status of gRPC's own code, which every client reads,
//! with its code and what it names as the `Failure` detail.

use koyo_proto::pool::v1 as pb;
use tonic::Status;

use super::{address, device, key_bytes};
use crate::failure::{ErrorCode, Failure};

/// `failure` as a status.
pub fn refusal(failure: &Failure) -> Status {
    use pb::failure::Details;
    let details = match &failure.code {
        ErrorCode::WrongKey { found } => Some(Details::Found(key_bytes(found))),
        ErrorCode::Unreachable { address } => Some(Details::Address(address.to_string())),
        ErrorCode::ServiceDown { package } => Some(Details::Package(package.clone())),
        _ => None,
    };
    let detail = pb::Failure {
        code: wire(&failure.code).into(),
        retryable: failure.retryable,
        details,
    };
    koyo_rpc::detail::status(category(&failure.code), failure.message.clone(), &detail)
}

/// What `status` refused: the failure its `Failure` detail says, when it has one this side
/// reads; else the gateway's own failure, in the status's words.
pub fn refused(status: &Status) -> Failure {
    let named = koyo_rpc::detail::of::<pb::Failure>(status).and_then(|detail| {
        Some(Failure {
            code: code(detail.code, detail.details)?,
            message: status.message().to_owned(),
            retryable: detail.retryable,
        })
    });
    named.unwrap_or_else(|| Failure::new(ErrorCode::Internal, status.message()))
}

/// The gRPC code a failure is of.
fn category(code: &ErrorCode) -> tonic::Code {
    match code {
        ErrorCode::NoNetwork
        | ErrorCode::Off
        | ErrorCode::NotAHost
        | ErrorCode::WrongKey { .. }
        | ErrorCode::NoStayAwake
        | ErrorCode::NoCode => tonic::Code::FailedPrecondition,
        ErrorCode::UnknownDevice | ErrorCode::NoContents => tonic::Code::NotFound,
        ErrorCode::Unreachable { .. } | ErrorCode::ServiceDown { .. } => tonic::Code::Unavailable,
        ErrorCode::NotInPool | ErrorCode::CodeRefused => tonic::Code::PermissionDenied,
        ErrorCode::PoolFull => tonic::Code::ResourceExhausted,
        ErrorCode::NotSaved | ErrorCode::Internal => tonic::Code::Internal,
        ErrorCode::Updating => tonic::Code::AlreadyExists,
    }
}

fn wire(code: &ErrorCode) -> pb::ErrorCode {
    match code {
        ErrorCode::NoNetwork => pb::ErrorCode::NoNetwork,
        ErrorCode::Off => pb::ErrorCode::Off,
        ErrorCode::NotAHost => pb::ErrorCode::NotAHost,
        ErrorCode::WrongKey { .. } => pb::ErrorCode::WrongKey,
        ErrorCode::NoStayAwake => pb::ErrorCode::NoStayAwake,
        ErrorCode::NoCode => pb::ErrorCode::NoCode,
        ErrorCode::UnknownDevice => pb::ErrorCode::UnknownDevice,
        ErrorCode::NoContents => pb::ErrorCode::NoContents,
        ErrorCode::Unreachable { .. } => pb::ErrorCode::Unreachable,
        ErrorCode::ServiceDown { .. } => pb::ErrorCode::ServiceDown,
        ErrorCode::NotInPool => pb::ErrorCode::NotInPool,
        ErrorCode::CodeRefused => pb::ErrorCode::CodeRefused,
        ErrorCode::PoolFull => pb::ErrorCode::PoolFull,
        ErrorCode::NotSaved => pb::ErrorCode::NotSaved,
        ErrorCode::Internal => pb::ErrorCode::Internal,
        ErrorCode::Updating => pb::ErrorCode::Updating,
    }
}

/// A failure's code as the wire numbers it, with what it names, when this side reads it: one it
/// knows, naming what that code names.
fn code(number: i32, details: Option<pb::failure::Details>) -> Option<ErrorCode> {
    use pb::failure::Details;
    Some(match (pb::ErrorCode::try_from(number).ok()?, details) {
        (pb::ErrorCode::WrongKey, Some(Details::Found(found))) => ErrorCode::WrongKey {
            found: device(&found).ok()?,
        },
        (pb::ErrorCode::Unreachable, Some(Details::Address(text))) => ErrorCode::Unreachable {
            address: address(&text).ok()?,
        },
        (pb::ErrorCode::ServiceDown, Some(Details::Package(package))) => {
            ErrorCode::ServiceDown { package }
        }
        (pb::ErrorCode::NoNetwork, _) => ErrorCode::NoNetwork,
        (pb::ErrorCode::Off, _) => ErrorCode::Off,
        (pb::ErrorCode::NotAHost, _) => ErrorCode::NotAHost,
        (pb::ErrorCode::NoStayAwake, _) => ErrorCode::NoStayAwake,
        (pb::ErrorCode::NoCode, _) => ErrorCode::NoCode,
        (pb::ErrorCode::UnknownDevice, _) => ErrorCode::UnknownDevice,
        (pb::ErrorCode::NoContents, _) => ErrorCode::NoContents,
        (pb::ErrorCode::NotInPool, _) => ErrorCode::NotInPool,
        (pb::ErrorCode::CodeRefused, _) => ErrorCode::CodeRefused,
        (pb::ErrorCode::PoolFull, _) => ErrorCode::PoolFull,
        (pb::ErrorCode::NotSaved, _) => ErrorCode::NotSaved,
        (pb::ErrorCode::Internal, _) => ErrorCode::Internal,
        (pb::ErrorCode::Updating, _) => ErrorCode::Updating,
        (
            pb::ErrorCode::Unspecified
            | pb::ErrorCode::WrongKey
            | pb::ErrorCode::Unreachable
            | pb::ErrorCode::ServiceDown,
            _,
        ) => return None,
    })
}
