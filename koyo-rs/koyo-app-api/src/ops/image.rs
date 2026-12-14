//! Pictures as an operation's JSON carries them: their bytes in base64 beside their MIME type, as
//! a relay hands them on as an MCP image block, and as bytes everywhere else.

use std::borrow::Cow;

use ::base64::engine::general_purpose::STANDARD;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::browser::ImageFormat;

/// The MIME type of a picture that is always a PNG: `image/png`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Png;

const PNG: &str = "image/png";
const JPEG: &str = "image/jpeg";

impl Serialize for Png {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(PNG)
    }
}

impl<'de> Deserialize<'de> for Png {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Png, D::Error> {
        let said = String::deserialize(deserializer)?;
        if said == PNG {
            Ok(Png)
        } else {
            Err(serde::de::Error::custom(format!(
                "a PNG's MIME type is {PNG}, not {said}"
            )))
        }
    }
}

impl JsonSchema for Png {
    fn schema_name() -> Cow<'static, str> {
        "Png".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "const": PNG })
    }
}

/// A picture's format as its MIME type: `image/png` or `image/jpeg`.
pub mod mime_type {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::{ImageFormat, JPEG, PNG};

    /// Writes `format` as its MIME type.
    ///
    /// # Errors
    /// The serializer's.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's serialize_with passes the field by reference"
    )]
    pub fn serialize<S: Serializer>(
        format: &ImageFormat,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match format {
            ImageFormat::Png => PNG,
            ImageFormat::Jpeg => JPEG,
        })
    }

    /// Reads a format from its MIME type.
    ///
    /// # Errors
    /// A MIME type of neither.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ImageFormat, D::Error> {
        match String::deserialize(deserializer)?.as_str() {
            PNG => Ok(ImageFormat::Png),
            JPEG => Ok(ImageFormat::Jpeg),
            other => Err(serde::de::Error::custom(format!("no picture is {other}"))),
        }
    }
}

/// A picture's bytes in base64.
pub mod base64 {
    use ::base64::Engine as _;
    use serde::{Deserialize, Deserializer, Serializer};

    use super::STANDARD;

    /// Writes `bytes` in base64.
    ///
    /// # Errors
    /// The serializer's.
    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    /// Reads bytes from base64.
    ///
    /// # Errors
    /// Text that isn't base64.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        STANDARD
            .decode(String::deserialize(deserializer)?)
            .map_err(serde::de::Error::custom)
    }
}

/// A PNG, as an operation's JSON carries it beside what else it answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PngImage {
    /// `image/png`.
    pub mime_type: Png,
    /// The picture, base64-encoded.
    #[serde(with = "base64")]
    #[schemars(with = "String")]
    pub data: Vec<u8>,
}

impl PngImage {
    /// A PNG of `data`.
    pub fn new(data: Vec<u8>) -> PngImage {
        PngImage {
            mime_type: Png,
            data,
        }
    }
}

