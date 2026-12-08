//! A file a message attaches, on its way to the host and back (`docs/remote.md` 6.4), as
//! `attachments.write` and `attachments.read` in `koyo-js/koyo-agent-host/src/protocol/methods.ts`
//! have it: in pieces of `wire::ATTACHMENT_PIECE_BYTES` at most, each piece's bytes base64 on
//! the wire.

use serde::{Deserialize, Serialize};

use super::model::Attachment;

/// A piece of a file the client attaches. Every piece of one file says the same `upload_id`,
/// and they go in order on one connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteParams {
    /// The upload's id, which the client makes.
    pub upload_id: String,
    #[serde(with = "as_base64")]
    pub data: Vec<u8>,
    /// With the last piece only: what the file is called and its type.
    pub end: Option<Ending>,
}

/// What an upload's last piece says of its file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ending {
    pub name: String,
    pub mime: String,
}

/// The attachment the last piece named in the host's folder; `None` before it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub attachment: Option<Attachment>,
}

/// Where to read an attachment from: its file in the host's folder, and the offset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadParams {
    pub file: String,
    pub offset: u64,
}

/// A piece of an attachment read back, and whether it reaches the file's end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    #[serde(with = "as_base64")]
    pub data: Vec<u8>,
    pub end: bool,
}

/// Bytes as the wire has them: base64, padded.
pub(super) mod as_base64 {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::de::Error as _;
    use serde::{Deserialize as _, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        STANDARD.decode(text).map_err(D::Error::custom)
    }
}
