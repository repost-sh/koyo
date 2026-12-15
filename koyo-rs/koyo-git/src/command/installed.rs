//! Where programs are found on this machine: on the [`search_path`], each by its path.

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::MetadataExt as _;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::SystemTime;

use super::{GitError, Result};

/// Where programs are looked for: a person's `PATH`, then where they're usually installed, as an
/// app started from the Finder has little of a `PATH`. Git's hooks run with it too.
pub(super) fn search_path() -> &'static OsString {
    static SEARCH: OnceLock<OsString> = OnceLock::new();
    SEARCH.get_or_init(|| {
        let path = std::env::var_os("PATH");
        let listed = path.iter().flat_map(std::env::split_paths);
        let usual = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
        std::env::join_paths(listed.chain(usual)).unwrap_or_default()
    })
}

/// The program `name` where it's first found on the [`search_path`] ([`installed_on`]).
pub(super) fn installed(name: &str) -> Option<PathBuf> {
    installed_on(search_path(), name)
}

/// The program `name` where it's first found on `search`, in its folders named by an absolute
/// path: a relative one would be looked in from wherever this process works. A program
/// is run by its path, not looked up by its name as it starts: with a `PATH` of its own to look
/// in, the standard library starts a named one by forking the app, whose child runs the app's
/// own `atfork` handlers before it becomes the program. The app holds the browser engine, and a
/// fork taken while one of the engine's threads held a lock left that child waiting on it for
/// good, the thread that asked for git with it (`docs/native-pages.md` 11). By its path it's
/// spawned, with no copy of the app in between.
fn installed_on(search: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(search)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|program| program.is_file())
}

/// A program as it's installed: where it's found on the [`search_path`], and that file as it is
/// there, so that one installed over it, or found first in its place, tells apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Installed {
    path: PathBuf,
    inode: u64,
    len: u64,
    modified: Option<SystemTime>,
}

impl Installed {
    /// The git installed now; none where none is found.
    pub(crate) fn git() -> Option<Installed> {
        let path = installed("git")?;
        let file = std::fs::metadata(&path).ok()?;
        Some(Installed {
            inode: file.ino(),
            len: file.len(),
            modified: file.modified().ok(),
            path,
        })
    }
}

/// The git installed on `search`, by its path: an error where none is, never a bare `git` for
/// the start to look up, which it would in the folders of the `PATH` it's given, a relative one
/// among them from wherever this process works.
pub(super) fn git_on(search: &OsStr) -> Result<PathBuf> {
    installed_on(search, "git").ok_or_else(|| GitError::refused("Git isn't installed."))
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_git_installed_is_an_error_never_a_git_looked_up_by_its_name_as_it_starts() {
        let found = super::git_on(std::ffi::OsStr::new("relative/bin"));
        assert_eq!(
            found.map_err(|error| error.message),
            Err("Git isn't installed.".to_owned())
        );
    }
}
