//! A message's files on the host (`docs/remote.md` 6.4): the client sends each one up in
//! pieces as the message is sent (`WriteAttachment`), and reads one back the same way
//! (`ReadAttachment`), so it needs no way into the host's folder. Pictures at a tile's size are read
//! many at a time (`ReadThumbnails`).

use std::io::{Read, Write};

use koyo_proto::chat::v1 as pb;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use super::{Client, ClientError, REQUEST_TIMEOUT};
use crate::ATTACHMENT_PIECE_BYTES;
use crate::kept::Rendition;
use crate::model::Attachment;

/// How many pieces may wait to go up while the host takes the ones before.
const PIECES_WAITING: usize = 2;

/// Takes a picture at a tile's size as it comes: its name and its bytes.
pub type EachThumbnail<'a> = dyn FnMut(&str, &[u8]) -> Result<(), ClientError> + 'a;

impl Client {
    /// Sends what `bytes` reads to the host as a file called `name`, of type `mime`, and gives
    /// the attachment the host named it as: in pieces, the last saying what the file is. Should
    /// the stream end before the last, the host drops what came and this fails.
    pub fn upload(
        &self,
        name: &str,
        mime: &str,
        bytes: &mut dyn Read,
    ) -> Result<Attachment, ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let (pieces, sent) = mpsc::channel(PIECES_WAITING);
        let mut rpcs = self.rpcs.clone();
        let request = self.request(ReceiverStream::new(sent), Some(REQUEST_TIMEOUT));
        let answered = runtime.spawn(async move { rpcs.chat.write_attachment(request).await });
        let most = u64::try_from(ATTACHMENT_PIECE_BYTES).unwrap_or(u64::MAX);
        loop {
            let mut data = Vec::with_capacity(ATTACHMENT_PIECE_BYTES);
            (&mut *bytes).take(most).read_to_end(&mut data)?;
            let last = data.len() < ATTACHMENT_PIECE_BYTES;
            let end = last.then(|| pb::AttachmentEnd {
                name: name.to_owned(),
                mime: mime.to_owned(),
            });
            let piece = pb::WriteAttachmentRequest {
                data: data.into(),
                end,
            };
            if pieces.blocking_send(piece).is_err() || last {
                break;
            }
        }
        drop(pieces);
        let written = runtime
            .block_on(answered)
            .map_err(|error| ClientError::Io(std::io::Error::other(error)))?
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        let attachment = koyo_rpc::call::required(written.attachment, "attachment")?;
        Ok(Attachment::from(attachment))
    }

    /// Writes the attachment `file`, as `rendition`, into `into` as the host reads it back, piece
    /// by piece.
    pub fn download(
        &self,
        file: &str,
        rendition: Rendition,
        into: &mut dyn Write,
    ) -> Result<(), ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpcs = self.rpcs.clone();
        let request = self.request(
            pb::ReadAttachmentRequest {
                file: file.to_owned(),
                rendition: rendition.number(),
            },
            None,
        );
        let opened = runtime.block_on(super::within(async move {
            rpcs.chat.read_attachment(request).await
        }))?;
        let mut stream = opened
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        while let Some(piece) = runtime
            .block_on(stream.message())
            .map_err(|status| ClientError::of(&status, &self.release))?
        {
            into.write_all(&piece.data)?;
        }
        Ok(())
    }

    /// Hands `each` the host's pictures `files` at a tile's size, one after the other as they come,
    /// by their names; those the host has no such copy of are left out.
    pub fn download_thumbnails(
        &self,
        files: &[String],
        each: &mut EachThumbnail<'_>,
    ) -> Result<(), ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpcs = self.rpcs.clone();
        let asked = pb::ReadThumbnailsRequest {
            files: files.to_vec(),
        };
        let request = self.request(asked, None);
        let opened = runtime.block_on(super::within(async move {
            rpcs.chat.read_thumbnails(request).await
        }))?;
        let mut stream = opened
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        while let Some(picture) = runtime
            .block_on(stream.message())
            .map_err(|status| ClientError::of(&status, &self.release))?
        {
            each(&picture.file, &picture.data)?;
        }
        Ok(())
    }
}
