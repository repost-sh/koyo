//! What an update is asked, each word of it checked as it's made: a version that is dotted
//! numbers and a commit's full hash, which together name a folder and nothing above it; an
//! `https://` address; a SHA-256; and a size a release could weigh.

use crate::enrol;

/// The most an artifact may weigh, 8 GiB, as a feed's image: a size above it is malformed.
const HEAVIEST: u64 = 8 * 1024 * 1024 * 1024;

/// What an update is asked: made only of a version, an `https://` folder, a SHA-256 and a
/// size that are each one ([`Request::new`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    version: String,
    commit: String,
    address: String,
    sha256: String,
    bytes: u64,
    end_terminals: bool,
}

impl Request {
    /// The update to `version`, as dotted numbers, built from `commit`, from the folder at the `https://` address
    /// `address`, whose artifact for this host's processor weighs `bytes` and hashes to
    /// `sha256`, in lowercase hex; ending what runs here only when `end_terminals`. An error
    /// says which isn't one.
    pub fn new(
        (version, commit): (&str, &str),
        address: &str,
        sha256: &str,
        bytes: u64,
        end_terminals: bool,
    ) -> Result<Request, String> {
        if !enrol::dotted(version) {
            return Err(format!("{version} isn't a version of Koyo's."));
        }
        if !enrol::commit(commit) {
            return Err(format!("{commit} isn't a commit's full hash."));
        }
        let https = address.strip_prefix("https://").is_some_and(|rest| {
            !rest.is_empty() && (rest.bytes()).all(|byte| byte.is_ascii_graphic() && byte != b'\'')
        });
        if !https {
            return Err(format!(
                "Koyo fetches a release over HTTPS alone, and {address} isn't an https:// address."
            ));
        }
        if !enrol::sha256(sha256) {
            return Err(format!("{sha256} isn't a SHA-256 in lowercase hex."));
        }
        if !(1..=HEAVIEST).contains(&bytes) {
            return Err(format!("{bytes} isn't what an artifact of Koyo's weighs."));
        }
        Ok(Request {
            version: version.to_owned(),
            commit: commit.to_owned(),
            address: address.trim_end_matches('/').to_owned(),
            sha256: sha256.to_owned(),
            bytes,
            end_terminals,
        })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// The folder, under `versions`, the build is installed in ([`crate::install::folder`]).
    pub fn folder(&self) -> String {
        crate::install::folder(&self.version, &self.commit)
    }

    /// The folder's address, with no `/` after it.
    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Whether it goes ahead though it ends terminals or chats at work.
    pub fn end_terminals(&self) -> bool {
        self.end_terminals
    }
}

/// The name of the Linux artifact of `version` for the processor `arch`, as
/// `script/host-artifact` makes it: `koyo-<version>-<arch>-unknown-linux-gnu.tar.gz`.
pub fn artifact(version: &str, arch: &str) -> String {
    format!("koyo-{version}-{arch}-unknown-linux-gnu.tar.gz")
}
