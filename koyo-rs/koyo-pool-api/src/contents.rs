//! Contents: bytes too many for a record, a file's, which a gateway keeps in a folder of its own
//! named by their SHA-256, the hash a record holds in their place (`records`). They're carried in
//! pieces of at most [`PIECE`] bytes: between gateways by `koyo.pool.v1.PoolService.ReadContents`,
//! to and from a gateway's own socket by `koyo.gateway.v1.GatewayService`'s `WriteRecords` and
//! `ReadContents`.

use std::fmt;
use std::str::FromStr;

use ring::digest::{Context, SHA256};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::device::{deserialize_fixed, serialize_fixed};

/// The most bytes a piece of contents carries: well under the 4 MiB a message may hold.
pub const PIECE: usize = 512 * 1024;

/// The SHA-256 of some contents, which names them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sha256([u8; 32]);

impl Sha256 {
    pub const fn from_bytes(bytes: [u8; 32]) -> Sha256 {
        Sha256(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The hash of `bytes`.
    pub fn of(bytes: &[u8]) -> Sha256 {
        let mut hashing = Hashing::new();
        hashing.update(bytes);
        hashing.finish()
    }
}

/// 64 lowercase hexadecimal digits, as the contents' file is named.
impl fmt::Display for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

impl fmt::Debug for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256({self})")
    }
}

impl FromStr for Sha256 {
    type Err = hex::FromHexError;

    fn from_str(text: &str) -> Result<Sha256, hex::FromHexError> {
        let mut hash = [0u8; 32];
        hex::decode_to_slice(text, &mut hash)?;
        Ok(Sha256(hash))
    }
}

/// Hexadecimal, as the records' file keeps it.
impl Serialize for Sha256 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize_fixed(&self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for Sha256 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Sha256, D::Error> {
        deserialize_fixed(deserializer, "a 32-byte SHA-256").map(Sha256)
    }
}

/// A SHA-256 taken as the bytes come.
pub struct Hashing(Context);

impl Hashing {
    pub fn new() -> Hashing {
        Hashing(Context::new(&SHA256))
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn finish(self) -> Sha256 {
        let mut hash = [0u8; 32];
        hash.copy_from_slice(self.0.finish().as_ref());
        Sha256(hash)
    }
}

impl Default for Hashing {
    fn default() -> Hashing {
        Hashing::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_is_hexadecimal_in_a_file() {
        let hash = Sha256::of(b"hello");
        assert_eq!(
            hash.to_string(),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(hash.to_string().parse::<Sha256>().unwrap(), hash);
        let json = serde_json::to_string(&hash).unwrap();
        assert_eq!(serde_json::from_str::<Sha256>(&json).unwrap(), hash);
    }
}
