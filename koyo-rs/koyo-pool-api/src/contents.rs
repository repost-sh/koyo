//! Contents (`docs/hosts.md` 5.2): bytes too many for a record, a file's, which a gateway keeps
//! in a folder of its own named by their SHA-256, the hash a record holds in their place
//! (`records`). A gateway that takes a record whose contents it lacks fetches them from a device
//! that has them, on a connection of their own beside the control connection, opened by a hello
//! whose intent is [`Intent::Contents`](crate::wire::Intent::Contents):
//!
//! 1. The caller asks for contents by their hash, a [`Want`].
//! 2. The host answers [`Has`]: their size, or that it lacks them.
//! 3. Having them, it sends their bytes in [`Piece`]s of [`PIECE`] bytes, the last one shorter,
//!    since a frame holds 1 MiB at most (`framing`).
//! 4. The caller checks what came against the hash it asked for, and asks for the next, until
//!    it has what it wanted and ends the connection. It may ask for the next before the answer
//!    to the last came: the host answers in the order asked.
//!
//! The local socket carries contents in the same pieces, written to the gateway and read from it.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::str::FromStr;
use std::time::Duration;

use ring::digest::{Context, SHA256};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_bytes::ByteBuf;

use crate::device::{deserialize_fixed, serialize_fixed};
use crate::framing::{self, FrameError};

/// The most bytes a [`Piece`] carries: half a frame, so the largest goes in one with room.
pub const PIECE: usize = 512 * 1024;

/// How long either side of a contents connection waits for the other's next frame, or for a
/// write to it to go through, before the connection counts as gone.
pub const WAIT: Duration = Duration::from_secs(10);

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

/// Hexadecimal where people read it (the records' file), a byte string on the wire.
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

/// What a caller asks for on a contents connection: the contents of this hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Want(pub Sha256);

/// The host's answer to a [`Want`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Has {
    /// It has them, this many bytes, which follow in [`Piece`]s.
    Contents { size: u64 },
    /// It has none by that hash.
    Lacks,
}

/// Some of the bytes of contents, at most [`PIECE`] of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Piece(pub ByteBuf);

/// Writes the `size` bytes `contents` reads to `out` as pieces.
pub fn send(mut out: impl Write, mut contents: impl Read, size: u64) -> Result<(), FrameError> {
    let mut left = size;
    let mut piece = vec![0u8; PIECE];
    while left > 0 {
        let len = PIECE.min(usize::try_from(left).unwrap_or(PIECE));
        contents.read_exact(&mut piece[..len])?;
        framing::write(&mut out, &Piece(ByteBuf::from(&piece[..len])))?;
        left -= len as u64;
    }
    Ok(())
}

/// Why contents didn't come whole.
#[derive(Debug)]
pub enum ReceiveError {
    Frame(FrameError),
    /// A piece ran past the size the contents were said to be.
    Overlong,
    /// What came couldn't be written where it was to go.
    Write(io::Error),
}

impl fmt::Display for ReceiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReceiveError::Frame(error) => write!(f, "{error}"),
            ReceiveError::Overlong => f.write_str("the contents ran past their size"),
            ReceiveError::Write(error) => write!(f, "couldn't keep the contents: {error}"),
        }
    }
}

impl std::error::Error for ReceiveError {}

impl From<FrameError> for ReceiveError {
    fn from(error: FrameError) -> Self {
        ReceiveError::Frame(error)
    }
}

/// Reads pieces from `input` until `size` bytes came, writes them to `into`, and returns their
/// hash.
pub fn receive(
    mut input: impl Read,
    size: u64,
    into: &mut impl Write,
) -> Result<Sha256, ReceiveError> {
    let mut hashing = Hashing::new();
    let mut left = size;
    while left > 0 {
        let Piece(bytes) = framing::read(&mut input)?;
        left = left
            .checked_sub(bytes.len() as u64)
            .ok_or(ReceiveError::Overlong)?;
        hashing.update(&bytes);
        into.write_all(&bytes).map_err(ReceiveError::Write)?;
    }
    Ok(hashing.finish())
}

/// Why a fetch brought nothing.
#[derive(Debug)]
pub enum FetchError {
    /// The host has no contents by that hash.
    Lacks,
    /// What came isn't what the hash names.
    Mismatch(Sha256),
    Receive(ReceiveError),
}

impl FetchError {
    /// Whether the connection can't carry another fetch: anything but the host lacking them.
    pub fn ends_connection(&self) -> bool {
        !matches!(self, FetchError::Lacks)
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::Lacks => f.write_str("the host has no such contents"),
            FetchError::Mismatch(found) => write!(f, "what came hashes to {found}"),
            FetchError::Receive(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for FetchError {}

impl From<FrameError> for FetchError {
    fn from(error: FrameError) -> Self {
        FetchError::Receive(ReceiveError::Frame(error))
    }
}

/// Asks the host on `stream`, a contents connection, for the contents `sha256`. The host answers
/// each [`Want`] in the order it was asked, so a caller may ask for some ahead and read each
/// answer as it comes ([`answer`]): a few dozen bytes each, they all fit what the connection
/// holds unread, and the host is never kept from reading the next while it writes.
pub fn want(stream: &TcpStream, sha256: Sha256) -> Result<(), FetchError> {
    stream.set_read_timeout(Some(WAIT)).map_err(FrameError::from)?;
    stream
        .set_write_timeout(Some(WAIT))
        .map_err(FrameError::from)?;
    framing::write(stream, &Want(sha256))?;
    Ok(())
}

/// Reads the host's answer on `stream` to the [`Want`] of `sha256`, the first not yet read, and
/// writes the contents to `into` as they come, each frame within [`WAIT`]: their size, once their
/// hash checked.
pub fn answer(stream: &TcpStream, sha256: Sha256, into: &mut impl Write) -> Result<u64, FetchError> {
    let size = match framing::read(stream)? {
        Has::Contents { size } => size,
        Has::Lacks => return Err(FetchError::Lacks),
    };
    let came = receive(stream, size, into).map_err(FetchError::Receive)?;
    if came != sha256 {
        return Err(FetchError::Mismatch(came));
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_is_hexadecimal_in_a_file_and_bytes_on_the_wire() {
        let hash = Sha256::of(b"hello");
        assert_eq!(
            hash.to_string(),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(hash.to_string().parse::<Sha256>().unwrap(), hash);
        let json = serde_json::to_string(&hash).unwrap();
        assert_eq!(serde_json::from_str::<Sha256>(&json).unwrap(), hash);
        let mut cbor = Vec::new();
        ciborium::into_writer(&hash, &mut cbor).unwrap();
        assert_eq!(cbor.len(), 2 + 32, "a 32-byte CBOR byte string");
    }

    #[test]
    fn contents_go_in_pieces_and_come_back_whole_with_their_hash() {
        let contents: Vec<u8> = (0..PIECE * 2 + 7).map(|n| (n % 251) as u8).collect();
        let mut sent = Vec::new();
        send(&mut sent, &contents[..], contents.len() as u64).unwrap();
        let mut pieces = 0;
        let mut reading = &sent[..];
        while !reading.is_empty() {
            let payload = framing::read_payload(&mut reading).unwrap();
            assert!(payload.len() <= framing::MAX_FRAME);
            pieces += 1;
        }
        assert_eq!(pieces, 3);
        let mut came = Vec::new();
        let hash = receive(&sent[..], contents.len() as u64, &mut came).unwrap();
        assert_eq!(came, contents);
        assert_eq!(hash, Sha256::of(&contents));
        assert!(matches!(
            receive(&sent[..], PIECE as u64 - 1, &mut Vec::new()),
            Err(ReceiveError::Overlong)
        ));
    }
}
