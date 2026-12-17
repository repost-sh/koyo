//! The values of this crate as the schema's messages, `koyo_proto::workspace::v1`, and back. Into
//! the wire nothing fails; out of it a message that leaves out what the value needs, names a kind
//! this side doesn't know, or says a number past what it holds, is [`Invalid`], which the side that
//! read it answers or reports as what doesn't read. A call's own answer converts from and to its
//! response; a refusal is a status with a `Failure` among its details (`failure`).

mod answers;
mod checkout;
mod cloud;
mod editor;
mod environment;
mod failure;
mod model;
mod moves;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use bytes::Bytes;
use koyo_pool_api::DeviceId;
use koyo_proto::workspace::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use crate::failure::{Code, Failure};
use crate::model::{Key, WorktreeId};

pub use failure::{refusal, refused};

impl From<Invalid> for Failure {
    fn from(invalid: Invalid) -> Self {
        Failure::new(Code::Invalid, invalid.0)
    }
}

/// The key of the project a call names, which it must name.
pub fn key(key: Option<pb::Key>) -> Result<Key, Invalid> {
    required(key, "the project's key")?.try_into()
}

/// The project a call names by its main checkout, and the worktree of it by its id.
pub fn worktree_of(project: String, worktree: String) -> (PathBuf, WorktreeId) {
    (path(project), WorktreeId(worktree))
}

/// A device of the pool, by its key's 32 bytes.
pub fn device(key: &[u8]) -> Result<DeviceId, Invalid> {
    let bytes = <[u8; 32]>::try_from(key)
        .map_err(|error| Invalid(format!("a device's key of {} bytes: {error}", key.len())))?;
    Ok(DeviceId::from_bytes(bytes))
}

/// Devices of the pool, each by its key's bytes.
pub fn devices(keys: &[Bytes]) -> Result<Vec<DeviceId>, Invalid> {
    keys.iter().map(|key| device(key)).collect()
}

/// A device's key as the wire carries it.
pub fn key_bytes(device: &DeviceId) -> Bytes {
    Bytes::copy_from_slice(device.as_bytes())
}

/// Devices' keys as the wire carries them.
pub fn keys_bytes(devices: &[DeviceId]) -> Vec<Bytes> {
    devices.iter().map(key_bytes).collect()
}

/// A path as the wire carries it.
pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A path the wire carried.
pub fn path(text: String) -> PathBuf {
    PathBuf::from(text)
}

/// A number the wire carried as 64 bits, of what this side counts in `usize`.
fn count(number: u64, name: &str) -> Result<usize, Invalid> {
    usize::try_from(number).map_err(|error| Invalid(format!("{name} {number}: {error}")))
}

/// What a value of an enum the wire numbers is, when it's one this side knows and not the one
/// that says nothing.
fn known<T>(number: i32, name: &str, read: impl FnOnce(i32) -> Option<T>) -> Result<T, Invalid> {
    read(number).ok_or_else(|| Invalid(format!("{name} {number} isn't one this side knows")))
}
