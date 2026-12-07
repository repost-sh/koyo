//! A message's files on its host (`docs/remote.md` 6.4), as this client has them: a draft's go
//! up as its message is sent, and what a message attached is read back, into a folder of the
//! client's to be drawn and opened, or into a draft to be sent again. The host names its files,
//! and a name of its is only ever one file of the folder it's read into.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use gpui_kit::Context;
use koyo_agent::agent_client::AgentClient;
use koyo_agent::client::ClientError;
use koyo_agent::protocol::ids::MessageId;
use koyo_agent::protocol::model::Attachment;

use super::Chats;
use super::attachments;
use super::timeline::{OpenPicture, Timeline};
use crate::blocking::{self, Blocking};

/// The files of a host's messages, and where this client keeps what it read of them.
#[derive(Clone)]
pub(super) struct HostFiles {
    client: Arc<AgentClient>,
    cache: PathBuf,
}

impl HostFiles {
    /// The host's file called `file`.
    pub(super) fn file(&self, file: &str) -> HostFile {
        HostFile {
            files: self.clone(),
            file: file.to_owned(),
        }
    }
}

impl Chats {
    /// The files of the host's messages, if there's a host and a folder to read them into.
    pub(super) fn host_files(&self) -> Option<HostFiles> {
        Some(HostFiles {
            client: self.client()?,
            cache: self.read_files_into.clone()?,
        })
    }
}

/// A file of the host's. It's told from another by its name and the folder it's read into.
#[derive(Clone)]
pub(super) struct HostFile {
    files: HostFiles,
    file: String,
}

impl Hash for HostFile {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.files.cache.hash(state);
        self.file.hash(state);
    }
}

impl HostFile {
    /// Where it is on this client, read from the host the first time.
    pub(super) fn here(&self, may: Blocking<'_>) -> Result<PathBuf, ClientError> {
        let HostFiles { client, cache } = &self.files;
        let path = cache.join(one_file(&self.file)?);
        if !path.exists() {
            read_into(client, &self.file, &path, may)?;
        }
        Ok(path)
    }
}

/// `file` as a name of one file in a folder, or why the host's name isn't.
fn one_file(file: &str) -> Result<&str, ClientError> {
    let mut parts = Path::new(file).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) => Ok(file),
        _ => Err(ClientError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the host named a file `{file}`, which isn't the name of one"),
        ))),
    }
}

/// Reads the host's `file` into `path`, whole or not at all.
fn read_into(
    client: &AgentClient,
    file: &str,
    path: &Path,
    _may: Blocking<'_>,
) -> Result<(), ClientError> {
    let folder = path.parent().unwrap_or(path);
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let partial = folder.join(format!(".{}", MessageId::fresh().0));
    let mut written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&partial)?;
    let read = client
        .download(file, &mut written)
        .and_then(|()| Ok(fs::rename(&partial, path)?));
    if read.is_err()
        && let Err(error) = fs::remove_file(&partial)
    {
        log::warn!("a file half read from the host, {}: {error}", partial.display());
    }
    read
}

/// Sends the files of `attached`, kept in a draft's `folder`, to the host, and says what the host
/// named each.
pub(super) fn upload(
    client: &AgentClient,
    folder: &Path,
    attached: &[Attachment],
    _may: Blocking<'_>,
) -> Result<Vec<Attachment>, ClientError> {
    (attached.iter())
        .map(|kept| {
            let mut file = File::open(folder.join(&kept.file))?;
            client.upload(&kept.name, &kept.mime, &mut file)
        })
        .collect()
}

/// Reads the host's file of `attachment` into a draft's `folder`, under a name of its own, as the
/// draft attaches it; or says why it can't, in the words of a file that can't be attached.
pub(super) fn into_draft(
    client: &AgentClient,
    attachment: &Attachment,
    folder: &Path,
    may: Blocking<'_>,
) -> Result<Attachment, String> {
    let extension = (Path::new(&attachment.file).extension())
        .and_then(OsStr::to_str)
        .unwrap_or("file");
    let file = attachments::fresh_name(extension);
    match read_into(client, &attachment.file, &folder.join(&file), may) {
        Ok(()) => Ok(Attachment {
            file,
            ..attachment.clone()
        }),
        Err(why) => Err(format!("Can't attach {}: {why}.", attachment.name)),
    }
}

impl Timeline {
    /// A person clicked a file a message attached: it's read from the host, then a picture opens
    /// over the chat, and anything else where the person would.
    pub(super) fn open_attached(
        &mut self,
        file: HostFile,
        picture: bool,
        cx: &mut Context<Self>,
    ) {
        let here = blocking::spawn(cx.background_executor(), move |may| file.here(may));
        cx.spawn(async move |timeline, cx| match here.await {
            Ok(path) if picture => {
                timeline.update(cx, |_, cx| cx.emit(OpenPicture(path))).ok();
            }
            Ok(path) => cx.update(|cx| cx.open_with_system(&path)),
            Err(error) => log::warn!("a file a message attached couldn't be read: {error}"),
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_the_host_gives_is_read_only_as_one_file_of_the_folder() {
        assert_eq!(one_file("0042.png").unwrap(), "0042.png");
        for outside in ["../0042.png", "/etc/passwd", "a/b.png", "", ".."] {
            assert!(one_file(outside).is_err(), "{outside:?}");
        }
    }
}
