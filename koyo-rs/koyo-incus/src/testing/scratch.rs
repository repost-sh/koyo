//! The folder of its own a stand-in, or a test that needs sockets of its own, takes under the
//! build's target folder ([`Scratch`]).

use std::fs::{File, OpenOptions, TryLockError};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io;
use std::path::{Path, PathBuf};

/// A folder of its own for a stand-in for `name`, under the build's target folder, emptied: the
/// first of the name's folders no stand-in holds, each named by a few digits of a hash of `name`
/// and its number, as a socket's path holds about a hundred bytes. The lock beside it holds it,
/// which its stand-in keeps while it listens, until the test drops it: two processes that run one
/// test at once, or two stand-ins started for one name, never share a folder, nor does a client
/// of one reach the other. A test that needs sockets of its own and no stand-in takes one too,
/// and keeps it while it runs.
pub struct Scratch {
    folder: PathBuf,
    pub(super) held: File,
}

impl Scratch {
    pub fn take(name: &str) -> io::Result<Scratch> {
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        let stem = format!("{:06x}", hasher.finish() & 0xff_ffff);
        let root = Path::new(env!("KOYO_TARGET_DIR")).join("ti");
        std::fs::create_dir_all(&root)?;
        let mut number = 0_u32;
        loop {
            let held = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(root.join(format!("{stem}.{number}.lock")))?;
            match held.try_lock() {
                Ok(()) => {
                    let folder = root.join(format!("{stem}.{number}"));
                    let _ = std::fs::remove_dir_all(&folder);
                    std::fs::create_dir_all(&folder)?;
                    return Ok(Scratch { folder, held });
                }
                Err(TryLockError::WouldBlock) => number += 1,
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
    }

    /// The folder, empty when it was taken.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub(super) fn socket(&self) -> PathBuf {
        self.folder.join("incus.sock")
    }
}
