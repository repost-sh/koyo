//! A message's files on its host (`docs/remote.md` 6.4), as this client has them: a draft's go
//! up as its message is sent, and what a message attached is read back, into a folder of the
//! client's to be drawn and opened, or into a draft to be sent again. A picture a tool gave back is
//! a file of the host's like them.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, Task};
use koyo_agent::client::ClientError;
use koyo_agent::ids::ThreadId;
use koyo_agent::kept::{self, Rendition};
use koyo_agent::methods::{ThreadParams, ThreadsPictures};
use koyo_agent::model::Attachment;
use koyo_agent::session::Session;

use super::Chats;
use super::attachments;
use super::drafts::Drafted;
use crate::blocking::Blocking;

/// The files of a host's messages, and where this client keeps what it read of them.
#[derive(Clone)]
pub(super) struct HostFiles {
    client: Arc<Session>,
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
    /// Every picture of thread `id` as its host lists them, however far back.
    pub(super) fn pictures(
        &self,
        id: ThreadId,
        cx: &App,
    ) -> Task<Result<Vec<Attachment>, ClientError>> {
        self.ahead_of_queue::<ThreadsPictures>(ThreadParams { thread_id: id }, cx)
    }

    /// The files of the host's messages, if there's a host and a folder to read them into.
    pub(super) fn host_files(&self) -> Option<HostFiles> {
        Some(HostFiles {
            client: self.client()?,
            cache: self.read_files_into.clone()?,
        })
    }
}

/// A file of the host's.
#[derive(Clone)]
pub(super) struct HostFile {
    files: HostFiles,
    file: String,
}

impl HostFile {
    /// What tells it from another: its name in the folder it's read into.
    pub(super) fn name(&self) -> PathBuf {
        self.files.cache.join(&self.file)
    }

    /// Where it is on this client as `rendition`, read from the host the first time.
    pub(super) fn here(
        &self,
        rendition: Rendition,
        _may: Blocking<'_>,
    ) -> Result<PathBuf, ClientError> {
        let HostFiles { client, cache } = &self.files;
        let path = kept::place(cache, &self.file, rendition)?;
        client.save(&self.file, rendition, &path)?;
        Ok(path)
    }
}

/// Where each of `files`, pictures of one host's, is on this client at a tile's size, by its name in
/// the folder it's read into (`HostFile::name`): those not here yet read from the host in one go.
/// One it has no such copy of is left out.
pub(super) fn thumbnails(
    files: &[HostFile],
    _may: Blocking<'_>,
) -> Result<HashMap<PathBuf, PathBuf>, ClientError> {
    let Some(HostFiles { client, cache }) = files.first().map(|file| &file.files) else {
        return Ok(HashMap::new());
    };
    let named = files.iter().map(|file| file.file.clone()).collect();
    let here = kept::thumbnails(named, cache, |missing| {
        client.save_thumbnails(missing, cache)
    })?;
    Ok(here
        .into_iter()
        .map(|(file, path)| (cache.join(file), path))
        .collect())
}

/// Sends the files of `attached` the host hasn't, kept in a draft's `folder`, to it, and says what
/// the host names each.
pub(super) fn upload(
    client: &Session,
    folder: &Path,
    attached: &[Drafted],
    _may: Blocking<'_>,
) -> Result<Vec<Attachment>, ClientError> {
    (attached.iter())
        .map(|Drafted { attachment: kept, on_host }| {
            if *on_host {
                return Ok(kept.clone());
            }
            let mut file = File::open(folder.join(&kept.file))?;
            client.upload(&kept.name, &kept.mime, &mut file)
        })
        .collect()
}

/// Reads the host's file of `attachment` into a draft's `folder`, under a name of its own, as the
/// draft attaches it; or says why it can't, in the words of a file that can't be attached.
pub(super) fn into_draft(
    client: &Session,
    attachment: &Attachment,
    folder: &Path,
    _may: Blocking<'_>,
) -> Result<Attachment, String> {
    let extension = (Path::new(&attachment.file).extension())
        .and_then(OsStr::to_str)
        .unwrap_or("file");
    let file = attachments::fresh_name(extension);
    match client.save(&attachment.file, Rendition::Whole, &folder.join(&file)) {
        Ok(()) => Ok(Attachment {
            file,
            ..attachment.clone()
        }),
        Err(why) => Err(format!("Can't attach {}: {why}.", attachment.name)),
    }
}
