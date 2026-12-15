//! The pool's records: a key, the value it holds and who wrote it.

use koyo_proto::pool::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use super::{bounded, device, fixed, key_bytes, signature};
use crate::contents::Sha256;
use crate::records::{Bytes, Key, Record, Value};

impl From<Key> for pb::Key {
    fn from(key: Key) -> Self {
        pb::Key {
            kind: key.kind.to_string(),
            name: key.name.to_string(),
        }
    }
}

impl TryFrom<pb::Key> for Key {
    type Error = Invalid;

    fn try_from(key: pb::Key) -> Result<Self, Invalid> {
        Ok(Key {
            kind: bounded(key.kind)?,
            name: bounded(key.name)?,
        })
    }
}

impl From<Value> for pb::Value {
    fn from(value: Value) -> Self {
        let kind = match value {
            Value::Removed => pb::value::Kind::Removed(pb::Removed {}),
            Value::Bytes(bytes) => pb::value::Kind::Bytes(bytes.as_slice().to_vec().into()),
            Value::Contents {
                sha256,
                size,
                executable,
            } => pb::value::Kind::Contents(pb::Contents {
                sha256: sha256.as_bytes().to_vec().into(),
                size,
                executable,
            }),
        };
        pb::Value { kind: Some(kind) }
    }
}

impl TryFrom<pb::Value> for Value {
    type Error = Invalid;

    fn try_from(value: pb::Value) -> Result<Self, Invalid> {
        Ok(match required(value.kind, "the record's value")? {
            pb::value::Kind::Removed(pb::Removed {}) => Value::Removed,
            pb::value::Kind::Bytes(bytes) => {
                Value::Bytes(Bytes::try_from(bytes.to_vec()).map_err(Invalid)?)
            }
            pb::value::Kind::Contents(contents) => Value::Contents {
                sha256: Sha256::from_bytes(fixed(&contents.sha256, "a SHA-256")?),
                size: contents.size,
                executable: contents.executable,
            },
        })
    }
}

impl From<Record> for pb::Record {
    fn from(record: Record) -> Self {
        pb::Record {
            key: Some(record.key.into()),
            value: Some(record.value.into()),
            at: record.at,
            device: key_bytes(&record.device),
            signature: record.signature.as_bytes().to_vec().into(),
        }
    }
}

impl TryFrom<pb::Record> for Record {
    type Error = Invalid;

    fn try_from(record: pb::Record) -> Result<Self, Invalid> {
        Ok(Record {
            key: required(record.key, "the record's key")?.try_into()?,
            value: required(record.value, "the record's value")?.try_into()?,
            at: record.at,
            device: device(&record.device)?,
            signature: signature(&record.signature)?,
        })
    }
}
