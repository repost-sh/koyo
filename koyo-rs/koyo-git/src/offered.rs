//! The ignored files a worktree's first arrival on a host offers to bring along (`docs/hosts.md`
//! H6, 4.4): settings a first run fails without, which no commit carries.

use std::path::Path;

use koyo_place::Place;

use crate::command::Result;
use crate::files;
use crate::remove::status;

/// The largest file offered: 1 MB.
const LARGEST: u64 = 1024 * 1024;
/// How many files are offered at most.
const MOST: usize = 200;

/// An ignored file a first arrival offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedFile {
    /// Its path in the worktree.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
}

/// The files git ignores in the worktree at `worktree`, in `place`, that its first arrival on a
/// host offers: those named `.env`, `.env.` and more, `.envrc` or `.dev.vars`, at any depth
/// outside folders that are ignored themselves, each at most 1 MB, and the first 200 of them by
/// path. What each is, and its size, is read of them all at once.
pub fn offered_files(place: &Place, worktree: &Path) -> Result<Vec<OfferedFile>> {
    let (_, ignored) = status(place, worktree)?;
    let named: Vec<&str> = (ignored.iter())
        .map(String::as_str)
        .filter(|path| offered_name(path))
        .collect();
    let kinds = files::kinds(place, worktree, &named)?;
    Ok((named.into_iter().zip(kinds))
        .filter_map(|(path, kind)| {
            let kind = kind?;
            let path = path.to_owned();
            (kind.file && kind.size <= LARGEST).then_some(OfferedFile { path, size: kind.size })
        })
        .take(MOST)
        .collect())
}

/// Whether a file at `path` is named as the files offered are. An ignored folder's path ends in
/// `/`, so it has no name.
fn offered_name(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(name, ".env" | ".envrc" | ".dev.vars") || name.starts_with(".env.")
}
