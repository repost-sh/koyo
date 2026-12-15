//! A device is its key: its id is its Ed25519 public key, and what it signs anyone holding the id
//! can check. The private half stays with whoever signs: the gateway's folder on a computer, the
//! system's key store on a phone. Either is written as PKCS#8 for TLS, whose certificate the key
//! signs ([`KeyPair::pkcs8`]).

use std::fmt;
use std::io;
use std::str::FromStr;

use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use serde_bytes::ByteArray;

/// A device's public key, which is its id.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId([u8; 32]);

impl DeviceId {
    pub const fn from_bytes(bytes: [u8; 32]) -> DeviceId {
        DeviceId(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Whether `signature` is this device's over `message`.
    pub fn verifies(&self, message: &[u8], signature: &Signature) -> bool {
        UnparsedPublicKey::new(&ED25519, &self.0)
            .verify(message, signature.as_bytes())
            .is_ok()
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceId({self})")
    }
}

impl FromStr for DeviceId {
    type Err = hex::FromHexError;

    /// A device's key as [`Display`](fmt::Display) writes it: 64 hexadecimal digits.
    fn from_str(text: &str) -> Result<DeviceId, hex::FromHexError> {
        let mut key = [0u8; 32];
        hex::decode_to_slice(text, &mut key)?;
        Ok(DeviceId(key))
    }
}

/// Hexadecimal where people read it (the pool's file), a byte string on the wire.
impl Serialize for DeviceId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize_fixed(&self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for DeviceId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<DeviceId, D::Error> {
        deserialize_fixed(deserializer, "a device's 32-byte Ed25519 public key").map(DeviceId)
    }
}

/// An Ed25519 signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signature([u8; 64]);

impl Signature {
    pub const fn from_bytes(bytes: [u8; 64]) -> Signature {
        Signature(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }
}

/// Hexadecimal where people read it, as a key is; a byte string on the wire.
impl Serialize for Signature {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize_fixed(&self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for Signature {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Signature, D::Error> {
        deserialize_fixed(deserializer, "a 64-byte Ed25519 signature").map(Signature)
    }
}

/// `bytes` as hexadecimal where people read it, a byte string on the wire.
pub(crate) fn serialize_fixed<S: Serializer, const N: usize>(
    bytes: &[u8; N],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if serializer.is_human_readable() {
        serializer.serialize_str(&hex::encode(bytes))
    } else {
        serializer.serialize_bytes(bytes)
    }
}

/// `N` bytes [`serialize_fixed`] wrote, `expecting` them.
pub(crate) fn deserialize_fixed<'de, D: Deserializer<'de>, const N: usize>(
    deserializer: D,
    expecting: &'static str,
) -> Result<[u8; N], D::Error> {
    if deserializer.is_human_readable() {
        deserializer.deserialize_str(Fixed(expecting))
    } else {
        deserializer.deserialize_bytes(Fixed(expecting))
    }
}

/// `N` bytes, as hexadecimal or as a byte string.
struct Fixed<const N: usize>(&'static str);

impl<const N: usize> Visitor<'_> for Fixed<N> {
    type Value = [u8; N];

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<[u8; N], E> {
        let mut bytes = [0u8; N];
        hex::decode_to_slice(text, &mut bytes).map_err(E::custom)?;
        Ok(bytes)
    }

    fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<[u8; N], E> {
        match <[u8; N]>::try_from(bytes) {
            Ok(fixed) => Ok(fixed),
            Err(_) => Err(E::invalid_length(bytes.len(), &self)),
        }
    }
}

/// The random bytes one side of a hello asks the other to sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Challenge(ByteArray<32>);

impl Challenge {
    /// A challenge no one could have guessed.
    pub fn new() -> io::Result<Challenge> {
        Ok(Challenge(ByteArray::new(random()?)))
    }

    pub const fn from_bytes(bytes: [u8; 32]) -> Challenge {
        Challenge(ByteArray::new(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Bytes from the system's secure random source.
pub fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|error| io::Error::other(format!("the system gave no random bytes: {error}")))?;
    Ok(bytes)
}

/// Whoever holds a device's private key: proves the device by signing.
pub trait Signer {
    fn device(&self) -> DeviceId;
    fn sign(&self, message: &[u8]) -> Signature;
}

/// What RFC 8410's PKCS#8 v1 document of an Ed25519 key is, DER, before the key's 32-byte seed:
/// a version 0, the algorithm `id-Ed25519`, and the seed as an octet string in an octet string.
const PKCS8_V1_BEFORE_SEED: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// A device's Ed25519 key pair, held whole: what signs for a computer, from the PKCS#8 its
/// gateway keeps in its folder, and for a phone, from the 32-byte seed the system's key store
/// keeps.
pub struct KeyPair {
    pair: Ed25519KeyPair,
    device: DeviceId,
    /// The key as PKCS#8: the document a computer's key came from, or a phone's seed written as
    /// one.
    pkcs8: Vec<u8>,
}

impl KeyPair {
    /// The key a PKCS#8 document holds.
    pub fn from_pkcs8(pkcs8: &[u8]) -> io::Result<KeyPair> {
        Ed25519KeyPair::from_pkcs8(pkcs8)
            .map(|pair| KeyPair::of(pair, pkcs8.to_vec()))
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))
    }

    /// The key `seed` makes: the same seed, the same key.
    pub fn from_seed(seed: &[u8; 32]) -> io::Result<KeyPair> {
        let pkcs8 = [PKCS8_V1_BEFORE_SEED.as_slice(), seed].concat();
        Ed25519KeyPair::from_seed_unchecked(seed)
            .map(|pair| KeyPair::of(pair, pkcs8))
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))
    }

    fn of(pair: Ed25519KeyPair, pkcs8: Vec<u8>) -> KeyPair {
        let mut public = [0u8; 32];
        public.copy_from_slice(pair.public_key().as_ref());
        KeyPair {
            pair,
            device: DeviceId(public),
            pkcs8,
        }
    }

    /// The key as a PKCS#8 document, what TLS signs with: a computer's as its gateway keeps it, a
    /// phone's seed as RFC 8410's version 1 writes it.
    pub fn pkcs8(&self) -> &[u8] {
        &self.pkcs8
    }
}

impl Signer for KeyPair {
    fn device(&self) -> DeviceId {
        self.device
    }

    fn sign(&self, message: &[u8]) -> Signature {
        let mut signature = [0u8; 64];
        signature.copy_from_slice(self.pair.sign(message).as_ref());
        Signature(signature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_hexadecimal_in_a_file_and_bytes_on_the_wire() {
        let id = DeviceId::from_bytes([0xab; 32]);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{}\"", "ab".repeat(32)));
        assert_eq!(serde_json::from_str::<DeviceId>(&json).unwrap(), id);
        let mut cbor = Vec::new();
        ciborium::into_writer(&id, &mut cbor).unwrap();
        assert_eq!(cbor.len(), 2 + 32, "a 32-byte CBOR byte string");
        assert_eq!(ciborium::from_reader::<DeviceId, _>(&cbor[..]).unwrap(), id);
        assert!("ab".parse::<DeviceId>().is_err());
    }

    #[test]
    fn a_seed_makes_one_key_whose_signatures_its_id_verifies() {
        let seed = random::<32>().unwrap();
        let key = KeyPair::from_seed(&seed).unwrap();
        assert_eq!(KeyPair::from_seed(&seed).unwrap().device(), key.device());
        let other = KeyPair::from_seed(&random::<32>().unwrap()).unwrap();
        assert_ne!(other.device(), key.device());
        let signature = key.sign(b"hello");
        assert!(key.device().verifies(b"hello", &signature));
        assert!(!key.device().verifies(b"other", &signature));
        assert!(!other.device().verifies(b"hello", &signature));
    }

    #[test]
    fn a_seed_written_as_pkcs8_is_the_same_key_to_tls() {
        let seed = random::<32>().unwrap();
        let key = KeyPair::from_seed(&seed).unwrap();
        let identity = koyo_rpc::tls::Identity::from_pkcs8(key.pkcs8()).unwrap();
        assert_eq!(&identity.key(), key.device().as_bytes());
        let generated = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let computer = KeyPair::from_pkcs8(generated.as_ref()).unwrap();
        assert_eq!(computer.pkcs8(), generated.as_ref());
        let identity = koyo_rpc::tls::Identity::from_pkcs8(computer.pkcs8()).unwrap();
        assert_eq!(&identity.key(), computer.device().as_bytes());
    }
}
