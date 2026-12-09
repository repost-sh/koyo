//! A container's files, read, written and removed through Incus as its root, so the server never
//! reaches into a container's disk itself (`docs/cloud.md` C8). A file written, and a folder
//! made, is `koyo`'s.

use koyo_incus::{Contents, Folder, IncusError, Push};

use crate::{Container, GID, UID};

impl Container {
    /// What the file `path` holds; nothing when it isn't there.
    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>, IncusError> {
        match self.incus.pull_file(&self.name, path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Writes `bytes` to the file `path`, in a folder that is there, replacing what it held. A
    /// new file is `koyo`'s, with `mode`; one that was there keeps its own, as Incus keeps them.
    pub fn write(&self, path: &str, bytes: &[u8], mode: u32) -> Result<(), IncusError> {
        let push = Push {
            path,
            uid: UID,
            gid: GID,
            mode,
            create_dirs: false,
        };
        self.incus.push_file(&self.name, &push, Contents::Bytes(bytes))
    }

    /// Makes the folder `path`, `koyo`'s with `mode`, in a folder that is there, unless it's
    /// there: one that is keeps its own owner and mode, as Incus keeps them.
    pub(crate) fn make_folder(&self, path: &str, mode: u32) -> Result<(), IncusError> {
        let folder = Folder {
            path,
            uid: UID,
            gid: GID,
            mode,
        };
        self.incus.make_folder(&self.name, &folder)
    }

    /// Removes the file, or the empty folder, `path`.
    pub fn remove(&self, path: &str) -> Result<(), IncusError> {
        self.incus.delete_file(&self.name, path)
    }
}
