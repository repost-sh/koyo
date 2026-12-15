//! Contents (`docs/hosts.md` 5.2): the bytes of the records that name contents, kept in the
//! gateway's folder, a file each named by its SHA-256 in hex, readable by its user alone. A file
//! is written beside them under a name of its own and moved into place once whole and hashed, so
//! contents are there whole or not at all; one no record names any more is deleted
//! (`gateway::records`), and so is anything else the folder holds when the gateway starts, which
//! a crash left.
//!
//! Contents go both ways in pieces of at most [`PIECE`] bytes, their size first: read out of the
//! folder to a member's `PoolService.ReadContents` or a local client's
//! `GatewayService.ReadContents` ([`pieces`]), and taken into it from a local client's
//! `WriteRecords` or a fetch, checked against their hash as they come ([`take`]).

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::PathBuf;

use bytes::Bytes;
use koyo_gateway_control::contents::{Hashing, PIECE};
use koyo_gateway_control::{Records, Sha256, random};
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_pool_api::convert::refusal;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::Status;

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

/// What a reader of contents is sent, in order: their size, then each piece.
pub enum Said {
    Size(u64),
    Piece(Bytes),
}

/// The contents `sha256`, read on a thread of the runtime's where it may block, as `message`
/// makes each of what's said of them a message `T`: their size, then their pieces, each sent as
/// the reader takes the one before. `NOT_FOUND` `ERROR_CODE_NO_CONTENTS` when the gateway keeps
/// none by that hash. Called on the runtime.
pub fn pieces<T: Send + 'static>(
    gateway: &Gateway,
    sha256: Sha256,
    message: fn(Said) -> T,
) -> Result<ReceiverStream<Result<T, Status>>, Status> {
    let opened = (gateway.contents.read(&sha256)).map_err(|error| {
        let failure = format!("Couldn't read the contents {sha256}: {error}");
        refusal(&Failure::new(ErrorCode::Internal, failure))
    })?;
    let Some((mut file, size)) = opened else {
        let failure = format!("This host keeps no contents {sha256}.");
        return Err(refusal(&Failure::new(ErrorCode::NoContents, failure)));
    };
    let (sending, sent) = mpsc::channel(2);
    tokio::task::spawn_blocking(move || {
        if sending.blocking_send(Ok(message(Said::Size(size)))).is_err() {
            return;
        }
        let mut left = size;
        while left > 0 {
            let length = usize::try_from(left).map_or(PIECE, |left| left.min(PIECE));
            let mut piece = vec![0; length];
            let next = match file.read_exact(&mut piece) {
                Ok(()) => Ok(message(Said::Piece(piece.into()))),
                Err(error) => Err(Status::internal(format!(
                    "the contents {sha256} couldn't be read: {error}"
                ))),
            };
            let ended = next.is_err();
            if sending.blocking_send(next).is_err() || ended {
                return;
            }
            left -= length as u64;
        }
    });
    Ok(ReceiverStream::new(sent))
}

/// Takes contents of `size` bytes, whose pieces `next` gives in turn, into a file of their own:
/// it, and their hash. A piece that takes them past `size`, or an end before it, is refused.
pub fn take(
    gateway: &Gateway,
    size: u64,
    mut next: impl FnMut() -> Result<Option<Bytes>, String>,
) -> Result<(Whole, Sha256), String> {
    let mut temp = (gateway.contents.temp())
        .map_err(|error| format!("couldn't keep contents: {error}"))?;
    let mut hashing = Hashing::new();
    let mut taken = 0u64;
    while taken < size {
        let piece = next()?.ok_or_else(|| format!("the contents ended at {taken} of {size} bytes"))?;
        taken += piece.len() as u64;
        if taken > size {
            return Err(format!("the contents ran past their {size} bytes"));
        }
        hashing.update(&piece);
        (temp.file.write_all(&piece)).map_err(|error| format!("couldn't keep contents: {error}"))?;
    }
    let whole = temp
        .whole()
        .map_err(|error| format!("couldn't keep contents: {error}"))?;
    Ok((whole, hashing.finish()))
}
