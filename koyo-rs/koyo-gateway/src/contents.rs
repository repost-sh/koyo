//! Contents (`docs/hosts.md` 5.2): the bytes of the records that name contents, kept in the
//! gateway's folder, a file each named by its SHA-256 in hex, readable by its user alone. A file
//! is written beside them under a name of its own and moved into place once whole and hashed, so
//! contents are there whole or not at all; one no record names any more is deleted
//! (`gateway::records`), and so is anything else the folder holds when the gateway starts, which
//! a crash left.
//!
//! The host's half of a contents connection (`koyo_gateway_control::contents`): the member that
//! called is sent the contents it wants, one after another, until it ends the connection, falls
//! silent for [`WAIT`], or is removed from the pool, which closes it with its other connections.
//! The local socket's reads and writes of contents are here too.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::net::TcpStream;
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;

use koyo_gateway_control::contents::{self, Has, WAIT, Want};
use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::{DeviceId, Failure, Records, Sha256, random};

use crate::forward::Ends;
use crate::gateway::Gateway;

/// The folder of the contents.
pub struct Store {
    dir: PathBuf,
}

/// A file contents are written to before they're known whole, deleted when dropped unless it was
/// found whole.
pub struct Temp {
    path: Option<PathBuf>,
    pub file: File,
}

/// Contents written whole to a file of their own beside the others, closed, so that any number
/// wait at once, until they're put in place: deleted when dropped unless they were.
pub struct Whole {
    path: Option<PathBuf>,
}

impl Temp {
    /// The contents written to it, whole: handed to the disk, and the file closed. The save of
    /// the records that name them, which flushes the disk's own cache (`kept::save`), makes
    /// them last before any record that names them does, once for a whole batch of them.
    pub fn whole(mut self) -> io::Result<Whole> {
        // SAFETY: the descriptor is the file's, open for as long as it's borrowed here.
        if unsafe { libc::fsync(self.file.as_raw_fd()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Whole {
            path: self.path.take(),
        })
    }
}

/// Deletes the file at `path`, if there's one.
fn delete(path: Option<&PathBuf>) {
    if let Some(path) = path
        && let Err(error) = fs::remove_file(path)
    {
        log::warn!("couldn't delete {}: {error}", path.display());
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        delete(self.path.as_ref());
    }
}

impl Drop for Whole {
    fn drop(&mut self) {
        delete(self.path.as_ref());
    }
}

impl Store {
    /// The contents in `dir`, made if it isn't there: every file in it that isn't contents
    /// `records` names is deleted.
    pub fn open(dir: PathBuf, records: &Records) -> io::Result<Store> {
        DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let named = (entry.file_name().to_str())
                .and_then(|name| name.parse::<Sha256>().ok())
                .is_some_and(|sha256| records.names(&sha256));
            if !named {
                log::info!("deleting {}, which no record names", entry.path().display());
                fs::remove_file(entry.path())?;
            }
        }
        Ok(Store { dir })
    }

    fn path(&self, sha256: &Sha256) -> PathBuf {
        self.dir.join(sha256.to_string())
    }

    /// A file of its own to write contents to.
    pub fn temp(&self) -> io::Result<Temp> {
        let name = format!("{:016x}.part", u64::from_le_bytes(random()?));
        let path = self.dir.join(name);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        Ok(Temp {
            path: Some(path),
            file,
        })
    }

    /// Puts `whole` in place as the contents `sha256`.
    pub fn place(&self, mut whole: Whole, sha256: &Sha256) -> io::Result<()> {
        if let Some(path) = &whole.path {
            fs::rename(path, self.path(sha256))?;
        }
        whole.path = None;
        Ok(())
    }

    /// The contents `sha256`, open, and their size; `None` when there are none by that hash.
    pub fn read(&self, sha256: &Sha256) -> io::Result<Option<(File, u64)>> {
        match File::open(self.path(sha256)) {
            Ok(file) => {
                let size = file.metadata()?.len();
                Ok(Some((file, size)))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Deletes the contents `unnamed`, which no record names.
    pub fn delete(&self, unnamed: &[Sha256]) {
        for sha256 in unnamed {
            if let Err(error) = fs::remove_file(self.path(sha256))
                && error.kind() != io::ErrorKind::NotFound
            {
                log::error!("couldn't delete the contents {sha256}: {error}");
            }
        }
    }
}

/// Serves the contents connection `stream`, which `peer`, a member, called, until it ends.
pub fn serve(gateway: &Arc<Gateway>, peer: DeviceId, stream: &TcpStream) {
    let ends = match Ends::wire(stream) {
        Ok(ends) => Arc::new(ends),
        Err(error) => {
            log::warn!("couldn't serve {peer} contents: {error}");
            return;
        }
    };
    let Some(id) = gateway.enlist_forward(peer, ends) else {
        return;
    };
    if let Err(error) = answer(gateway, stream) {
        log::debug!("the contents connection of {peer} ended: {error}");
    }
    gateway.forwards.forget(&peer, id);
}

/// Answers each [`Want`] on `stream` until the caller ends the connection.
fn answer(gateway: &Gateway, stream: &TcpStream) -> Result<(), FrameError> {
    stream.set_read_timeout(Some(WAIT))?;
    stream.set_write_timeout(Some(WAIT))?;
    loop {
        let Want(sha256) = match framing::read(stream) {
            Ok(want) => want,
            Err(FrameError::Closed) => return Ok(()),
            Err(error) => return Err(error),
        };
        match gateway.contents.read(&sha256) {
            Ok(Some((file, size))) => {
                framing::write(stream, &Has::Contents { size })?;
                contents::send(stream, file, size)?;
            }
            Ok(None) => framing::write(stream, &Has::Lacks)?,
            Err(error) => {
                log::error!("couldn't read the contents {sha256}: {error}");
                framing::write(stream, &Has::Lacks)?;
            }
        }
    }
}

/// Answers a local client's read of the contents `sha256` on `stream`: their size, then them.
pub fn read_local(gateway: &Gateway, stream: &UnixStream, sha256: Sha256) -> Result<(), FrameError> {
    let (file, size) = match gateway.contents.read(&sha256) {
        Ok(Some(open)) => open,
        Ok(None) => return framing::write(stream, &Err::<u64, _>(Failure::NoContents(sha256))),
        Err(error) => {
            let failure = Failure::Failed(format!("couldn't read the contents {sha256}: {error}"));
            return framing::write(stream, &Err::<u64, _>(failure));
        }
    };
    framing::write(stream, &Ok::<u64, Failure>(size))?;
    contents::send(stream, file, size)
}

/// Takes the contents of `size` bytes a local client sends on `stream` into a file of their own:
/// it, and their hash.
pub fn take_local(
    gateway: &Gateway,
    stream: &UnixStream,
    size: u64,
) -> Result<(Whole, Sha256), String> {
    let mut temp = gateway
        .contents
        .temp()
        .map_err(|error| format!("couldn't keep contents: {error}"))?;
    let sha256 = contents::receive(stream, size, &mut temp.file)
        .map_err(|error| format!("the contents didn't come whole: {error}"))?;
    let whole = temp
        .whole()
        .map_err(|error| format!("couldn't keep contents: {error}"))?;
    Ok((whole, sha256))
}
