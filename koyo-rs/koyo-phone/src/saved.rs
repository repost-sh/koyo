//! The last pool the phone read, in its folder as `pool.json` (`docs/remote.md` 4: "it keeps the
//! last list it read to know where to connect"), kept as a device keeps its files
//! (`koyo_gateway_wire::kept`).

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// Where the pool is kept in `folder`.
pub fn file(folder: &Path) -> PathBuf {
    folder.join("pool.json")
}

/// Forgets the pool kept in `folder`.
pub fn forget(folder: &Path) -> io::Result<()> {
    match fs::remove_file(file(folder)) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
