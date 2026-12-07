//! What a device says of itself in words, bounded where it is decoded and where it is set
//! (`docs/remote.md` 4, 5.5): its name, shown and never trusted, and the release its hello comes
//! with. Neither grows a frame past its bound, nor breaks a line of a log it is written to.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A device's name: the label it gives itself, at most [`Name::MAX`] bytes, with no control
/// characters.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Name(String);

impl Name {
    /// The most bytes a name holds: as many as the host name `gethostname` gives a gateway.
    pub const MAX: usize = 255;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Name {
    type Error = String;

    fn try_from(name: String) -> Result<Name, String> {
        if name.len() > Name::MAX {
            return Err(format!(
                "a device's name is at most {} bytes; this one is {}",
                Name::MAX,
                name.len()
            ));
        }
        if name.chars().any(char::is_control) {
            return Err("a device's name has no control characters".to_owned());
        }
        Ok(Name(name))
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Name {
    type Err = String;

    fn from_str(name: &str) -> Result<Name, String> {
        Name::try_from(name.to_owned())
    }
}

/// A Koyo release as a hello says it, "1.9.0": at most [`Release::MAX`] bytes of printable
/// ASCII, with no spaces.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Release(String);

impl Release {
    /// The most bytes a release holds.
    pub const MAX: usize = 64;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Release {
    type Error = String;

    fn try_from(release: String) -> Result<Release, String> {
        if release.len() > Release::MAX {
            return Err(format!(
                "a release is at most {} bytes; this one is {}",
                Release::MAX,
                release.len()
            ));
        }
        if !release.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err("a release is printable ASCII with no spaces".to_owned());
        }
        Ok(Release(release))
    }
}

impl fmt::Display for Release {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Release {
    type Err = String;

    fn from_str(release: &str) -> Result<Release, String> {
        Release::try_from(release.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cbor(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        ciborium::into_writer(&text, &mut out).unwrap();
        out
    }

    #[test]
    fn a_name_is_bounded_where_it_is_set_and_where_it_is_decoded() {
        let longest = "é".repeat(Name::MAX / 2);
        assert_eq!(longest.parse::<Name>().unwrap().as_str(), longest);
        let over = "x".repeat(Name::MAX + 1);
        assert!(over.parse::<Name>().is_err());
        assert!("two\nlines".parse::<Name>().is_err());
        assert!(ciborium::from_reader::<Name, _>(&cbor(&over)[..]).is_err());
        assert!(ciborium::from_reader::<Name, _>(&cbor("forged\n2026 INFO")[..]).is_err());
        assert!(serde_json::from_str::<Name>(&format!("\"{over}\"")).is_err());
        let name: Name = ciborium::from_reader(&cbor("Felipe’s iPhone")[..]).unwrap();
        assert_eq!(name.to_string(), "Felipe’s iPhone");
    }

    #[test]
    fn a_release_is_bounded_printable_ascii() {
        assert_eq!(
            "1.9.0-dev+3a1f".parse::<Release>().unwrap().as_str(),
            "1.9.0-dev+3a1f"
        );
        assert!("1".repeat(Release::MAX + 1).parse::<Release>().is_err());
        for refused in ["1.9 beta", "1.9\n", "1.9\u{1b}[2J", "1.9é"] {
            assert!(refused.parse::<Release>().is_err(), "{refused:?} was taken");
            assert!(ciborium::from_reader::<Release, _>(&cbor(refused)[..]).is_err());
        }
    }
}
