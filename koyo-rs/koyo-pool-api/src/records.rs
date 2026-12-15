//! The pool's records (`docs/hosts.md` 5.2): what the devices of the pool say beside the pool,
//! each a value under a key, which any device of the pool may write. A key is a kind, which the
//! records' users choose (`file`, `account`), and a name within it. A value is a few bytes, at
//! most [`MAX_VALUE`]; or contents, too many bytes for a record, named by their hash and kept
//! apart (`contents`); or removed, which is a record too, so a removal holds as a value does.
//!
//! A record carries the time its device wrote it, by that device's clock, and the device's
//! signature, made with the key its pool entry is signed with. Two records of one key merge as
//! the pool's entries do: the later wins, and of two of one time, the greater device, then the
//! greater value, so every copy picks the same one whatever order they meet in. A set of
//! records takes one only where whoever holds the set admits it: on a gateway, a record whose
//! signature its device made and whose device is a member of the pool.
//!
//! The records travel a page at a time, at most [`PAGE`] of them, which goes in one message
//! whatever they hold (`convert::tests`): between gateways, the whole set as their connection
//! opens and each change after; to the gateway's own clients, what a client reads and follows.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

use crate::contents::Sha256;
use crate::device::{DeviceId, Signature, Signer};
use crate::pool::now_ms;

/// The most bytes a record's value holds: an account with its token and its usage takes less
/// than a kilobyte, so this leaves room and keeps the whole set small enough to hold and to send
/// to every peer as its control connection opens. More is contents.
pub const MAX_VALUE: usize = 4 * 1024;

/// The most records a page holds: the largest records, a page of them, go in one frame.
pub const PAGE: usize = 128;

/// A part of a record's key: text of at most `MAX` bytes with no control characters, so no
/// record's key breaks a line of a log it's written to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Bounded<const MAX: usize>(Cow<'static, str>);

/// What a record is about, as its users name it: `file`, `account`. Each kind the devices write
/// is declared once, in `kinds`.
pub type Kind = Bounded<64>;

/// A record's name within its kind, `claude/skills/x/SKILL.md`: as long as a path macOS takes.
pub type KeyName = Bounded<1024>;

impl<const MAX: usize> Bounded<MAX> {
    pub const MAX: usize = MAX;

    /// `text`, a kind or a name this crate declares (`kinds`).
    ///
    /// # Panics
    /// Where `text` isn't one, which, as every caller is a constant, stops the build.
    pub(crate) const fn declared(text: &'static str) -> Bounded<MAX> {
        assert!(fits(text.as_bytes(), MAX), "a declared part of a key is one");
        Bounded(Cow::Borrowed(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether `text` is at most `max` bytes with no control character: none of C0, DEL or C1, as
/// UTF-8 writes them.
const fn fits(text: &[u8], max: usize) -> bool {
    if text.len() > max {
        return false;
    }
    let mut at = 0;
    while at < text.len() {
        let byte = text[at];
        let c1 = byte == 0xc2 && at + 1 < text.len() && text[at + 1] >= 0x80 && text[at + 1] <= 0x9f;
        if byte < 0x20 || byte == 0x7f || c1 {
            return false;
        }
        at += 1;
    }
    true
}

impl<const MAX: usize> TryFrom<String> for Bounded<MAX> {
    type Error = String;

    fn try_from(text: String) -> Result<Bounded<MAX>, String> {
        if text.len() > MAX {
            return Err(format!(
                "this part of a record's key is {} bytes, past its most, {MAX}",
                text.len()
            ));
        }
        if !fits(text.as_bytes(), MAX) {
            return Err("a record's key has no control characters".to_owned());
        }
        Ok(Bounded(Cow::Owned(text)))
    }
}

impl<const MAX: usize> std::str::FromStr for Bounded<MAX> {
    type Err = String;

    fn from_str(text: &str) -> Result<Bounded<MAX>, String> {
        Bounded::try_from(text.to_owned())
    }
}

impl<const MAX: usize> fmt::Display for Bounded<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a record is of: a kind, and a name within it. One record of a key is held at a time.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Key {
    pub kind: Kind,
    pub name: KeyName,
}

/// `kind/name`.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.kind, self.name)
    }
}

/// A record's few bytes, at most [`MAX_VALUE`]: hexadecimal in a file, a byte string on the
/// wire.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bytes(Vec<u8>);

impl Bytes {
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl TryFrom<Vec<u8>> for Bytes {
    type Error = String;

    fn try_from(bytes: Vec<u8>) -> Result<Bytes, String> {
        if bytes.len() > MAX_VALUE {
            return Err(format!(
                "a record's value is at most {MAX_VALUE} bytes; this one is {}: keep it as contents",
                bytes.len()
            ));
        }
        Ok(Bytes(bytes))
    }
}

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            serializer.serialize_str(&hex::encode(&self.0))
        } else {
            serializer.serialize_bytes(&self.0)
        }
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Bytes, D::Error> {
        if deserializer.is_human_readable() {
            deserializer.deserialize_str(BytesVisitor)
        } else {
            deserializer.deserialize_byte_buf(BytesVisitor)
        }
    }
}

struct BytesVisitor;

impl Visitor<'_> for BytesVisitor {
    type Value = Bytes;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at most {MAX_VALUE} bytes")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Bytes, E> {
        Bytes::try_from(hex::decode(text).map_err(E::custom)?).map_err(E::custom)
    }

    fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<Bytes, E> {
        Bytes::try_from(bytes.to_vec()).map_err(E::custom)
    }

    fn visit_byte_buf<E: de::Error>(self, bytes: Vec<u8>) -> Result<Bytes, E> {
        Bytes::try_from(bytes).map_err(E::custom)
    }
}

/// What a record says of its key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    /// The key is removed: nothing is there, and an older value doesn't come back.
    Removed,
    Bytes(Bytes),
    /// Contents kept apart, named by their hash, `size` bytes (`contents`); `executable` when
    /// they're a file that runs as a program, as a skill's script is.
    Contents {
        sha256: Sha256,
        size: u64,
        executable: bool,
    },
}

impl Value {
    /// The few bytes the value says, if it says any.
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Bytes(bytes) => Some(bytes.as_slice()),
            Value::Removed | Value::Contents { .. } => None,
        }
    }

    /// The contents the value names, if it names any.
    pub fn contents(&self) -> Option<Sha256> {
        match self {
            Value::Contents { sha256, .. } => Some(*sha256),
            Value::Removed | Value::Bytes(_) => None,
        }
    }
}

/// A value of a key, as a device of the pool wrote it, signed by its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub(crate) key: Key,
    pub(crate) value: Value,
    /// When it was written: milliseconds since the Unix epoch, by its device's clock.
    pub(crate) at: u64,
    pub(crate) device: DeviceId,
    /// The device's signature of the rest ([`message`]).
    pub(crate) signature: Signature,
}

impl Record {
    /// `signer`'s record of `key`: `value`, written `at`.
    pub fn signed(signer: &dyn Signer, key: Key, value: Value, at: u64) -> Record {
        let device = signer.device();
        let signature = signer.sign(&message(&device, &key, &value, at));
        Record {
            key,
            value,
            at,
            device,
            signature,
        }
    }

    /// `signer`'s record of `key`: `value`, written when it `changed` by its clock, a file's
    /// modification time, or now for `None`, and stamped later than `after`, the time of the
    /// latest record of the key it knows of, so it wins over that.
    pub fn written(
        signer: &dyn Signer,
        key: Key,
        value: Value,
        changed: Option<u64>,
        after: Option<u64>,
    ) -> Record {
        let at = changed
            .unwrap_or_else(now_ms)
            .max(after.map_or(0, |at| at.saturating_add(1)));
        Record::signed(signer, key, value, at)
    }

    pub fn key(&self) -> &Key {
        &self.key
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn at(&self) -> u64 {
        self.at
    }

    /// The device that wrote it.
    pub fn device(&self) -> DeviceId {
        self.device
    }

    /// Whether its device signed it, with its key.
    pub fn holds(&self) -> bool {
        self.device.verifies(
            &message(&self.device, &self.key, &self.value, self.at),
            &self.signature,
        )
    }

    /// Whether this record wins over `other`, of the same key: the later, and of two of one
    /// time, the greater device, then the greater value, so every copy picks the same one.
    pub fn wins_over(&self, other: &Record) -> bool {
        (self.at, &self.device, &self.value) > (other.at, &other.device, &other.value)
    }
}

/// What a device signs of its record: a fixed label, its key, the time, then the record's key
/// and value. The time is 8 bytes big-endian; the kind and the name each their length, 2 bytes
/// big-endian, then their bytes; the value a byte for what it is, 0 removed, 1 bytes and 2
/// contents, then for bytes their length, 4 bytes big-endian, and the bytes, for contents their
/// hash and their size, 8 bytes big-endian.
fn message(device: &DeviceId, key: &Key, value: &Value, at: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(128 + key.name.0.len());
    out.extend_from_slice(b"koyo pool record\0");
    out.extend_from_slice(device.as_bytes());
    out.extend_from_slice(&at.to_be_bytes());
    for text in [&key.kind.0, &key.name.0] {
        out.extend_from_slice(&(text.len() as u16).to_be_bytes());
        out.extend_from_slice(text.as_bytes());
    }
    match value {
        Value::Removed => out.push(0),
        Value::Bytes(bytes) => {
            out.push(1);
            out.extend_from_slice(&(bytes.0.len() as u32).to_be_bytes());
            out.extend_from_slice(&bytes.0);
        }
        Value::Contents {
            sha256,
            size,
            executable,
        } => {
            out.push(2);
            out.extend_from_slice(sha256.as_bytes());
            out.extend_from_slice(&size.to_be_bytes());
            out.push(u8::from(*executable));
        }
    }
    out
}

/// What a merge, or dropping a device's records, changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The records taken, each newer than the one held for its key before, if any.
    pub taken: Vec<Record>,
    /// The keys whose record went with its device: nothing is said of them now.
    pub dropped: Vec<Key>,
    /// The contents a record named before and none names now.
    pub unnamed: Vec<Sha256>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.taken.is_empty() && self.dropped.is_empty() && self.unnamed.is_empty()
    }
}

/// A set of records, one per key, and the contents they name. Kept in a file as the list of its
/// records.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<Record>", into = "Vec<Record>")]
pub struct Records {
    held: BTreeMap<Key, Record>,
    /// How many records name each contents.
    named: BTreeMap<Sha256, usize>,
}

impl Records {
    pub fn get(&self, key: &Key) -> Option<&Record> {
        self.held.get(key)
    }

    /// Every record, by key.
    pub fn iter(&self) -> impl Iterator<Item = &Record> {
        self.held.values()
    }

    /// The records of `kind`, by name.
    pub fn of_kind<'a>(&'a self, kind: &'a Kind) -> impl Iterator<Item = &'a Record> {
        self.held.values().filter(move |record| record.key.kind == *kind)
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// Whether a record names the contents `sha256`.
    pub fn names(&self, sha256: &Sha256) -> bool {
        self.named.contains_key(sha256)
    }

    /// Whether `record` wins over the record held for its key, or none is held.
    pub fn is_newer(&self, record: &Record) -> bool {
        self.held
            .get(&record.key)
            .is_none_or(|held| record.wins_over(held))
    }

    /// Takes in each of `records` that `admits` and that is newer than the one held for its
    /// key: what changed. Merged in any order, the same records leave every copy the same.
    pub fn merge(
        &mut self,
        records: impl IntoIterator<Item = Record>,
        admits: &dyn Fn(&Record) -> bool,
    ) -> Change {
        let mut change = Change::default();
        for record in records {
            if !self.is_newer(&record) || !admits(&record) {
                continue;
            }
            change.taken.retain(|taken| taken.key != record.key);
            change.taken.push(record.clone());
            if let Some(sha256) = record.value.contents() {
                *self.named.entry(sha256).or_default() += 1;
            }
            if let Some(replaced) = self.held.insert(record.key.clone(), record) {
                self.unname(&replaced, &mut change.unnamed);
            }
        }
        self.settle(&mut change);
        change
    }

    /// Drops the record of every device `keeps` doesn't keep: what changed.
    pub fn keep(&mut self, keeps: &dyn Fn(&DeviceId) -> bool) -> Change {
        let mut change = Change::default();
        let (kept, dropped) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|(_, record)| keeps(&record.device));
        self.held = kept;
        for (key, record) in dropped {
            self.unname(&record, &mut change.unnamed);
            change.dropped.push(key);
        }
        self.settle(&mut change);
        change
    }

    /// One less record names what `record` names.
    fn unname(&mut self, record: &Record, unnamed: &mut Vec<Sha256>) {
        let Some(sha256) = record.value.contents() else {
            return;
        };
        if let Some(count) = self.named.get_mut(&sha256) {
            *count -= 1;
            if *count == 0 {
                self.named.remove(&sha256);
                unnamed.push(sha256);
            }
        }
    }

    /// Leaves in `change`'s unnamed contents only those no record names now, once each.
    fn settle(&self, change: &mut Change) {
        change.unnamed.sort_unstable();
        change.unnamed.dedup();
        change.unnamed.retain(|sha256| !self.names(sha256));
    }
}

/// The records a file lists, the latest of each key.
impl From<Vec<Record>> for Records {
    fn from(records: Vec<Record>) -> Records {
        let mut set = Records::default();
        set.merge(records, &|_| true);
        set
    }
}

impl From<Records> for Vec<Record> {
    fn from(records: Records) -> Vec<Record> {
        records.held.into_values().collect()
    }
}

#[cfg(test)]
mod tests;
