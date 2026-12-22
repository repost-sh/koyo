//! The last pool the phone read, in its folder as `pool.json` (`docs/remote.md` 4: "it keeps the
//! last list it read to know where to connect"), kept as a device keeps its files
//! (`koyo_pool_api::kept`).

use std::io;
use std::path::{Path, PathBuf};

use koyo_pool_api::kept;

/// Where the pool is kept in `folder`.
pub fn file(folder: &Path) -> PathBuf {
    folder.join("pool.json")
}

/// Forgets the pool kept in `folder`.
pub fn forget(folder: &Path) -> io::Result<()> {
    kept::remove(&file(folder))
}
