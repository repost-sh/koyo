//! What a device says of itself in words, bounded where it is decoded and where it is set: its
//! name, shown and never trusted, and the build it runs, the release it is of and the commit it
//! was built from. None grows a message past its bound, nor breaks a line of a log it is written
//! to.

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

/// A Koyo release, "1.9.0": at most [`Release::MAX`] bytes of printable ASCII, with no spaces.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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

/// The commit a build was made from: its full hash in lowercase hexadecimal, 40 digits of a
/// SHA-1 repository's or 64 of a SHA-256 one's, as `git rev-parse HEAD` says it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Commit(String);

impl Commit {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Commit {
    type Error = String;

    fn try_from(commit: String) -> Result<Commit, String> {
        let hex = commit
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if !matches!(commit.len(), 40 | 64) || !hex {
            return Err(format!(
                "a commit is its full hash, 40 or 64 lowercase hexadecimal digits, not {commit:?}"
            ));
        }
        Ok(Commit(commit))
    }
}

impl fmt::Display for Commit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Commit {
    type Err = String;

    fn from_str(commit: &str) -> Result<Commit, String> {
        Commit::try_from(commit.to_owned())
    }
}

/// A Koyo build: the release it is of, and the commit it was built from. Two builds of one
/// release differ by their commit, and have no order: a device that runs another build than this
/// one's can be updated to this one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Build {
    pub release: Release,
    pub commit: Commit,
}

/// "1.9.0 (3a1f2b3c)": the release, and the commit's first eight digits.
impl fmt::Display for Build {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let short = self.commit.0.get(..8).unwrap_or(&self.commit.0);
        write!(f, "{} ({short})", self.release)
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

    #[test]
    fn a_commit_is_a_full_hash_in_lowercase_hex() {
        let sha1 = "3a1f2b3c4d5e6f708192a3b4c5d6e7f801234567";
        assert_eq!(sha1.parse::<Commit>().unwrap().as_str(), sha1);
        assert!(
            "ab".repeat(32).parse::<Commit>().is_ok(),
            "a SHA-256 repository's"
        );
        for refused in [
            "3a1f2b3c",
            &sha1.to_uppercase(),
            &format!("{sha1} "),
            &"g".repeat(40),
        ] {
            assert!(refused.parse::<Commit>().is_err(), "{refused:?} was taken");
            assert!(serde_json::from_str::<Commit>(&format!("{refused:?}")).is_err());
        }
        let build = Build {
            release: "1.9.0".parse().unwrap(),
            commit: sha1.parse().unwrap(),
        };
        assert_eq!(build.to_string(), "1.9.0 (3a1f2b3c)");
    }
}
