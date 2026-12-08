//! koyo-git's own file acts on a checkout and its repository, where they are (`docs/cloud.md`
//! 3.3, C8): this machine's files, as they always were; or a container's, read, written and
//! removed through Incus, and, where a folder is made or files are looked at, a plain command
//! of Koyo's own there ([`There`]): `mkdir -p`, one `stat` for a whole list of files, and
//! `realpath`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use koyo_place::{Container, Place};

use crate::command::{Ended, GitError, Result, There, spelled};

/// What a file is, as `lstat` says: whether it's a regular file, and its size in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kind {
    pub file: bool,
    pub size: u64,
}

/// The type bits of a mode, and those of a regular file.
const TYPE: u32 = 0o170_000;
const REGULAR: u32 = 0o100_000;

/// Makes the folder `folder`, and those it's in, where they aren't yet.
pub(crate) fn make_folders(place: &Place, folder: &Path) -> Result<()> {
    let made = match place {
        Place::Here => std::fs::create_dir_all(folder).map_err(|error| error.to_string()),
        Place::Container(container) => {
            let argv = words(&["mkdir", "-p", "--"], [spelled(folder)]);
            run(container, argv, "/").and_then(|ended| succeeded(&ended))
        }
    };
    made.map_err(|error| {
        GitError::refused(format!("Could not create {}: {error}", folder.display()))
    })
}

/// `path` spelled the way git lists it, with symlinks and `..` resolved; as it is where it
/// can't be.
pub(crate) fn real_path(place: &Place, path: &Path) -> PathBuf {
    match place {
        Place::Here => std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned()),
        Place::Container(container) => {
            let argv = words(&["realpath", "--"], [spelled(path)]);
            match run(container, argv, "/") {
                Ok(ended) if ended.status.success() => {
                    let said = String::from_utf8_lossy(&ended.stdout);
                    PathBuf::from(said.strip_suffix('\n').unwrap_or(&said))
                }
                _ => path.to_owned(),
            }
        }
    }
}

/// Copies the file `from` to `to`, replacing what `to` held; nothing when `from` isn't there.
pub(crate) fn copy(place: &Place, from: &Path, to: &Path) -> std::result::Result<(), String> {
    match place {
        Place::Here => match std::fs::copy(from, to) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        },
        Place::Container(container) => match container.read(&spelled(from)) {
            Ok(Some(bytes)) => (container.write(&spelled(to), &bytes, 0o644))
                .map_err(|error| error.to_string()),
            Ok(None) => Ok(()),
            Err(error) => Err(error.to_string()),
        },
    }
}

/// Removes the file `path`, if it can.
pub(crate) fn remove(place: &Place, path: &Path) {
    match place {
        Place::Here => {
            std::fs::remove_file(path).ok();
        }
        Place::Container(container) => {
            container.remove(&spelled(path)).ok();
        }
    }
}

/// What each of `paths`, in the folder `folder`, is, as `lstat` says: none for one that isn't
/// there.
pub(crate) fn kinds(place: &Place, folder: &Path, paths: &[&str]) -> Result<Vec<Option<Kind>>> {
    match place {
        Place::Here => Ok((paths.iter())
            .map(|path| {
                let metadata = std::fs::symlink_metadata(folder.join(path)).ok()?;
                Some(Kind {
                    file: metadata.is_file(),
                    size: metadata.len(),
                })
            })
            .collect()),
        Place::Container(container) => stat(container, folder, paths, false),
    }
}

/// Whether each of `paths`, in the folder `folder`, is there, its symlinks followed.
pub(crate) fn exist(place: &Place, folder: &Path, paths: &[&str]) -> Result<Vec<bool>> {
    match place {
        Place::Here => Ok((paths.iter()).map(|path| folder.join(path).exists()).collect()),
        Place::Container(container) => {
            let kinds = stat(container, folder, paths, true)?;
            Ok(kinds.iter().map(Option::is_some).collect())
        }
    }
}

/// Whether `path` is there, in `place`, its symlinks followed; here, `false` too where it can't
/// be told.
pub fn exists(place: &Place, path: &Path) -> Result<bool> {
    match place {
        Place::Here => Ok(path.exists()),
        Place::Container(container) => {
            let kinds = stat(container, Path::new("/"), &[&spelled(path)], true)?;
            Ok(kinds.first().is_some_and(Option::is_some))
        }
    }
}

/// What one `stat` in `container`, in the folder `folder`, says of each of `paths`: `lstat`'s,
/// or with their symlinks followed when `follow`; none for one it can't say, as one that isn't
/// there. Each is said as its mode, its size and its path as given, the last ending in a NUL.
fn stat(
    container: &Container,
    folder: &Path,
    paths: &[&str],
    follow: bool,
) -> Result<Vec<Option<Kind>>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let options: &[&str] = if follow { &["stat", "-L"] } else { &["stat"] };
    let mut argv = words(options, ["--printf", "%f %s %n\\0", "--"].map(str::to_owned));
    argv.extend(paths.iter().map(|path| (*path).to_owned()));
    let unseen = |error: &str| {
        GitError::refused(format!("Couldn't look at the files in {}: {error}", folder.display()))
    };
    let ended = run(container, argv, &spelled(folder)).map_err(|error| unseen(&error))?;
    if !matches!(ended.status.code(), Some(0 | 1)) {
        return Err(unseen(&said(&ended)));
    }
    let printed = String::from_utf8_lossy(&ended.stdout);
    let seen: HashMap<&str, Kind> = (printed.split('\0'))
        .filter_map(|entry| {
            let mut fields = entry.splitn(3, ' ');
            let (mode, size, path) = (fields.next()?, fields.next()?, fields.next()?);
            let mode = u32::from_str_radix(mode, 16).ok()?;
            let kind = Kind {
                file: mode & TYPE == REGULAR,
                size: size.parse().ok()?,
            };
            Some((path, kind))
        })
        .collect();
    Ok(paths.iter().map(|path| seen.get(path).copied()).collect())
}

/// Runs `argv` in `container`, in the folder `cwd`, to its end.
fn run(container: &Container, argv: Vec<String>, cwd: &str) -> std::result::Result<Ended, String> {
    There::new(container, argv, cwd.to_owned()).output()
}

/// Nothing when `ended` says its command succeeded; else what it said.
fn succeeded(ended: &Ended) -> std::result::Result<(), String> {
    if ended.status.success() {
        Ok(())
    } else {
        Err(said(ended))
    }
}

/// What a command that ended as `ended` said, or how it ended when it said nothing.
fn said(ended: &Ended) -> String {
    let said = String::from_utf8_lossy(&ended.stderr).trim().to_owned();
    if said.is_empty() {
        ended.status.to_string()
    } else {
        said
    }
}

/// `fixed`, then `rest`, as an argv.
fn words(fixed: &[&str], rest: impl IntoIterator<Item = String>) -> Vec<String> {
    let fixed = fixed.iter().map(|word| (*word).to_owned());
    fixed.chain(rest).collect()
}
