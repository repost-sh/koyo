//! A harness's version: the first `x.y.z` and what follows it up to a space that its
//! `--version` prints (`2.1.3 (Claude Code)` is `2.1.3`), or all it prints when that has none;
//! read again whenever the file the executable leads to changes ([`Stamp`]), as an update in
//! place changes it, and never kept when it couldn't be read. Two versions are ordered by their
//! numbers, a pre-release before its release ([`compare`]).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// How long `<harness> --version` may take.
const VERSION_LIMIT: Duration = Duration::from_secs(10);

/// What tells one file from another, and from itself changed: its device and inode, its size
/// and its modification time, through the links that lead to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
}

impl Stamp {
    /// The stamp of the file `path` leads to now; `None` when there's none.
    pub fn of(path: &Path) -> Option<Stamp> {
        let found = std::fs::metadata(path).ok()?;
        Some(Stamp {
            device: found.dev(),
            inode: found.ino(),
            size: found.size(),
            modified: (found.mtime(), found.mtime_nsec()),
        })
    }
}

/// Each executable's version, kept until its file changes.
#[derive(Default)]
pub struct Versions(HashMap<PathBuf, (Stamp, String)>);

impl Versions {
    /// The version of `executable`, run in the environment `login`: the one kept while its file
    /// is the same, else read now.
    pub fn of(&mut self, executable: &Path, login: &[(OsString, OsString)]) -> Option<String> {
        let stamp = Stamp::of(executable)?;
        if let Some((kept, version)) = self.0.get(executable)
            && *kept == stamp
        {
            return Some(version.clone());
        }
        let version = read(executable, login)?;
        self.0
            .insert(executable.to_owned(), (stamp, version.clone()));
        Some(version)
    }
}

/// What `executable --version` says its version is, run in the environment `login`; `None`
/// when it fails or prints nothing, which is logged.
fn read(executable: &Path, login: &[(OsString, OsString)]) -> Option<String> {
    let mut command = Command::new(executable);
    command
        .arg("--version")
        .env_clear()
        .envs(login.iter().map(|(name, value)| (name, value)));
    match crate::login::output(command, VERSION_LIMIT) {
        Ok(printed) => version_in(&String::from_utf8_lossy(&printed)),
        Err(error) => {
            log::warn!("couldn't read the version of {}: {error}", executable.display());
            None
        }
    }
}

/// The version `printed` says: its first `x.y.z` and what follows it up to a space, else all of
/// it trimmed; `None` for nothing.
pub fn version_in(printed: &str) -> Option<String> {
    let printed = printed.trim();
    let bytes = printed.as_bytes();
    let found = (0..bytes.len())
        .filter(|&start| start == 0 || !bytes[start - 1].is_ascii_digit())
        .find_map(|start| triple_at(bytes, start).map(|end| (start, end)));
    match found {
        Some((start, end)) => {
            let rest = &printed[end..];
            let to = rest.find(char::is_whitespace).unwrap_or(rest.len());
            Some(printed[start..end + to].to_owned())
        }
        None => (!printed.is_empty()).then(|| printed.to_owned()),
    }
}

/// The end of the `x.y.z` that starts at `start` of `bytes`, if one does.
fn triple_at(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    for part in 0..3 {
        if part > 0 {
            (bytes.get(at) == Some(&b'.')).then_some(())?;
            at += 1;
        }
        let digits = bytes[at..].iter().take_while(|byte| byte.is_ascii_digit()).count();
        (digits > 0).then_some(())?;
        at += digits;
    }
    Some(at)
}

/// A version as it's ordered: its numbers, and what follows them after a `-`, a pre-release.
fn parts(version: &str) -> Option<(Vec<u64>, Option<&str>)> {
    let (numbers, pre) = match version.split_once('-') {
        Some((numbers, pre)) => (numbers, Some(pre)),
        None => (version, None),
    };
    let numbers = (numbers.split('.'))
        .map(|number| number.parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    Some((numbers, pre))
}

/// How version `a` is ordered against `b`: by their numbers, then a pre-release before the
/// release; `None` when either isn't a version of numbers.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let ((a_numbers, a_pre), (b_numbers, b_pre)) = (parts(a)?, parts(b)?);
    Some(a_numbers.cmp(&b_numbers).then(match (a_pre, b_pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a_pre), Some(b_pre)) => a_pre.cmp(b_pre),
    }))
}

/// The newest of `versions`, those that aren't versions of numbers left out.
pub fn newest<'a>(versions: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    (versions.into_iter())
        .filter(|version| parts(version).is_some())
        .max_by(|a, b| compare(a, b).unwrap_or(Ordering::Equal))
}
