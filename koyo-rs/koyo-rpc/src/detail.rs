//! A refusal's detail: a message of the service's own beside the status's code and words, in
//! the place gRPC keeps it (`grpc-status-details-bin`, a `google.rpc.Status` whose details hold
//! it), so a client of any language reads it as its library reads any.

use prost::{Message as _, Name};
use tonic::{Code, Status};

/// A status of `code` saying `message`, with `detail`.
pub fn status<T: Name>(code: Code, message: impl Into<String>, detail: &T) -> Status {
    let message = message.into();
    let details = tonic_types::Status {
        code: code as i32,
        message: message.clone(),
        details: prost_types::Any::from_msg(detail).into_iter().collect(),
    };
    Status::with_details(code, message, details.encode_to_vec().into())
}

/// The detail of type `T` that `status` carries, when it carries one.
pub fn of<T: Name + Default>(status: &Status) -> Option<T> {
    let details = tonic_types::Status::decode(status.details()).ok()?;
    details
        .details
        .iter()
        .find_map(|any| any.to_msg::<T>().ok())
}
