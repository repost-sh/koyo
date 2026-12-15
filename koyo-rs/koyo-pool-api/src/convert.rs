//! The pool's values as the schema's messages, `koyo_proto::pool::v1`, and what a gateway says of
//! itself to its machine's processes as `koyo_proto::gateway::v1`'s (`local`), and back. Into the wire
//! nothing fails; out of it a message that leaves out what a value needs, or says what the value
//! can't hold, is [`Invalid`]. A value that reads still holds only as it was signed: a merge takes
//! an entry or a record only where its device's signature verifies (`pool`, `records`). A refusal
//! is a status with a `Failure` among its details (`failure`).

mod failure;
mod local;
mod pool;
mod records;
mod update;

#[cfg(test)]
mod tests;

use std::net::SocketAddr;

use bytes::Bytes;
use koyo_rpc::call::Invalid;

use crate::contents::Sha256;
use crate::device::{DeviceId, Signature};

pub use failure::{refusal, refused};

/// A device of the pool, by its key's 32 bytes.
pub fn device(key: &[u8]) -> Result<DeviceId, Invalid> {
    fixed(key, "a device's key").map(DeviceId::from_bytes)
}

/// The SHA-256 of some contents, by its 32 bytes.
pub fn sha256(bytes: &[u8]) -> Result<Sha256, Invalid> {
    fixed(bytes, "a SHA-256").map(Sha256::from_bytes)
}

/// A device's key as the wire carries it.
pub fn key_bytes(device: &DeviceId) -> Bytes {
    Bytes::copy_from_slice(device.as_bytes())
}

/// An address as the wire carries it, `100.101.102.103:6278` or `[fd7a:115c:a1e0::1]:6278`.
pub fn address(text: &str) -> Result<SocketAddr, Invalid> {
    text.parse()
        .map_err(|error| Invalid(format!("the address {text:?}: {error}")))
}

/// A signature, by its 64 bytes.
fn signature(bytes: &[u8]) -> Result<Signature, Invalid> {
    fixed(bytes, "a signature").map(Signature::from_bytes)
}

/// `bytes`, which must be `N` of them, as `what` is.
fn fixed<const N: usize>(bytes: &[u8], what: &str) -> Result<[u8; N], Invalid> {
    <[u8; N]>::try_from(bytes)
        .map_err(|error| Invalid(format!("{what} of {} bytes, not {N}: {error}", bytes.len())))
}

/// `text` as a bounded text of the pool's, `T`, which says why it isn't one.
fn bounded<T: TryFrom<String, Error = String>>(text: String) -> Result<T, Invalid> {
    T::try_from(text).map_err(Invalid)
}

/// What a value of an enum the wire numbers is, when it's one this side knows and not the one
/// that says nothing.
fn known<T>(number: i32, name: &str, read: impl FnOnce(i32) -> Option<T>) -> Result<T, Invalid> {
    read(number).ok_or_else(|| Invalid(format!("{name} {number} isn't one this side knows")))
}
