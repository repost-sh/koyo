//! A file of the host's kept on this device: a message's attachment or a tool's picture, read from
//! the host once and whole, into a folder of the device's, under the name the host gave it.

use std::collections::HashMap;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use koyo_proto::chat::v1 as pb;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::client::ClientError;
use crate::ids::MessageId;
use crate::session::Session;

/// How much of a picture is read of the host: the file as it's kept there, or a light copy the
/// host makes of it, a WebP no bigger than what it's shown at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rendition {
    Whole,
    /// At a phone's screen's size.
    Screen,
}

impl Rendition {
    /// The rendition as the wire asks for it.
    pub(crate) fn number(self) -> i32 {
        i32::from(match self {
            Rendition::Whole => pb::Rendition::Unspecified,
            Rendition::Screen => pb::Rendition::Screen,
        })
    }

    /// What `file` read as this is called on this device, beside its other renditions.
    fn name(self, file: &str) -> String {
        match self {
            Rendition::Whole => file.to_owned(),
            Rendition::Screen => format!("{file}.screen.webp"),
        }
    }
}

/// Where the host's `file` read as `rendition` is kept in `folder`, or why its name isn't one of a
/// file there.
pub fn place(folder: &Path, file: &str, rendition: Rendition) -> Result<PathBuf, ClientError> {
    if is_name(file) {
        return Ok(folder.join(rendition.name(file)));
    }
    Err(ClientError::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("the host named a file `{file}`, which isn't the name of one"),
    )))
}

fn is_name(file: &str) -> bool {
    let mut parts = Path::new(file).components();
    matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    )
}

/// Where the host's picture `file` at a tile's size is kept in `folder`.
fn thumbnail(folder: &Path, file: &str) -> PathBuf {
    folder.join(format!("{file}.thumbnail.webp"))
}

/// Where each of the host's pictures `files` is in `folder` at a tile's size: those that aren't
/// there are read first, all at once, as `read` does ([`Session::save_thumbnails`]). One the host
/// has no such copy of is left out.
pub fn thumbnails<E>(
    files: Vec<String>,
    folder: &Path,
    read: impl FnOnce(&[String]) -> Result<(), E>,
) -> Result<HashMap<String, PathBuf>, E> {
    let named = files.into_iter().filter(|file| is_name(file));
    let (mut here, missing): (Vec<_>, Vec<_>) =
        named.partition(|file| thumbnail(folder, file).exists());
    if !missing.is_empty() {
        read(&missing)?;
        here.extend(
            missing
                .into_iter()
                .filter(|file| thumbnail(folder, file).exists()),
        );
    }
    let placed = here.into_iter().map(|file| {
        let path = thumbnail(folder, &file);
        (file, path)
    });
    Ok(placed.collect())
}

/// Has `write` write the file at `path`, all of it or nothing, for the person alone to read.
fn whole(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), ClientError>,
) -> Result<(), ClientError> {
    let folder = path.parent().unwrap_or(path);
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let partial = folder.join(format!(".{}", MessageId::fresh().0));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&partial)?;
    let written = write(&mut file).and_then(|()| Ok(fs::rename(&partial, path)?));
    if written.is_err()
        && let Err(error) = fs::remove_file(&partial)
    {
        log::warn!(
            "a file half read from the host, {}: {error}",
            partial.display()
        );
    }
    written
}

/// The files being read of a host, each by where it will be: one asked for again meanwhile waits for
/// it rather than read it twice.
#[derive(Default)]
pub(crate) struct Saving(Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>);

impl Saving {
    /// Has `save` put the file at `path`, unless it's there by the time it's its turn.
    fn once(
        &self,
        path: &Path,
        save: impl FnOnce() -> Result<(), ClientError>,
    ) -> Result<(), ClientError> {
        let turn = Arc::clone(self.0.lock().entry(path.to_owned()).or_default());
        let _mine = turn.lock();
        let saved = if path.exists() { Ok(()) } else { save() };
        self.0.lock().remove(path);
        saved
    }
}

impl Session {
    /// Reads the host's `file` as `rendition` into `path`, unless it's there: all of it or nothing,
    /// once, for the person alone to read. Blocks like [`Session::download`].
    pub fn save(&self, file: &str, rendition: Rendition, path: &Path) -> Result<(), ClientError> {
        self.saving.once(path, || {
            whole(path, |written| self.download(file, rendition, written))
        })
    }

    /// Reads the host's pictures `files` into `folder`, each at a tile's size, as [`thumbnails`]
    /// looks for them. Blocks like [`Session::download`].
    pub fn save_thumbnails(&self, files: &[String], folder: &Path) -> Result<(), ClientError> {
        self.download_thumbnails(files, &mut |file, data| {
            whole(&thumbnail(folder, file), |written| {
                Ok(written.write_all(data)?)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn a_name_the_host_gives_is_only_ever_one_file_of_the_folder() {
        let folder = Path::new("/kept");
        let whole = place(folder, "0042.png", Rendition::Whole).unwrap();
        assert_eq!(whole, folder.join("0042.png"));
        let light = place(folder, "0042.png", Rendition::Screen).unwrap();
        assert_eq!(light, folder.join("0042.png.screen.webp"));
        for outside in ["../0042.png", "/etc/passwd", "a/b.png", "", ".."] {
            assert!(
                place(folder, outside, Rendition::Screen).is_err(),
                "{outside:?}"
            );
        }
    }

    #[test]
    fn a_file_asked_for_while_its_read_is_read_once() {
        let folder = std::env::temp_dir().join(format!("koyo-saving-{}", MessageId::fresh().0));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("0042.png");
        let saving = Saving::default();
        let read = AtomicUsize::new(0);
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| {
                    let saved = saving.once(&path, || {
                        read.fetch_add(1, Ordering::Relaxed);
                        Ok(fs::write(&path, "whole")?)
                    });
                    saved.unwrap();
                });
            }
        });
        assert_eq!(read.into_inner(), 1);
        assert!(saving.0.into_inner().is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_the_thumbnails_that_arent_here_are_read_and_those_the_host_hasnt_are_left_out() {
        let folder = std::env::temp_dir().join(format!("koyo-kept-{}", MessageId::fresh().0));
        fs::create_dir(&folder).unwrap();
        fs::write(thumbnail(&folder, "here.png"), "small").unwrap();
        let files = ["here.png", "host.png", "gone.png", "../out.png"].map(str::to_owned);
        let read = thumbnails(files.to_vec(), &folder, |missing| {
            assert_eq!(missing, ["host.png", "gone.png"]);
            fs::write(thumbnail(&folder, "host.png"), "small")
        });
        let mut read: Vec<_> = read.unwrap().into_keys().collect();
        read.sort();
        assert_eq!(read, ["here.png", "host.png"]);
        fs::remove_dir_all(folder).unwrap();
    }
}
