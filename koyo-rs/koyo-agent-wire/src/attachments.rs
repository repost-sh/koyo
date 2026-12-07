//! A message's files on the host (`docs/remote.md` 6.4): the client sends each one up in
//! pieces as the message is sent, and reads one back the same way, so it needs no way into the
//! host's folder.

use std::io::{Read, Write};

use serde::de::Error as _;

use crate::agent_client::AgentClient;
use crate::client::ClientError;
use crate::protocol::attachments::{Ending, ReadParams, WriteParams};
use crate::protocol::methods::{AttachmentsRead, AttachmentsWrite};
use crate::protocol::model::Attachment;
use crate::protocol::wire::ATTACHMENT_PIECE_BYTES;

impl AgentClient {
    /// Sends what `bytes` reads to the host as a file called `name`, of type `mime`, and gives
    /// the attachment the host named it as. Its pieces all go on one connection: should that
    /// end before the last, the host drops what came and this fails. Blocks, so call it off
    /// the UI thread.
    pub fn upload(
        &self,
        name: &str,
        mime: &str,
        bytes: &mut dyn Read,
    ) -> Result<Attachment, ClientError> {
        let connection = self.connection()?;
        let upload_id = uuid::Uuid::now_v7().to_string();
        let most = u64::try_from(ATTACHMENT_PIECE_BYTES).unwrap_or(u64::MAX);
        loop {
            let mut data = Vec::with_capacity(ATTACHMENT_PIECE_BYTES);
            (&mut *bytes).take(most).read_to_end(&mut data)?;
            let last = data.len() < ATTACHMENT_PIECE_BYTES;
            let end = last.then(|| Ending {
                name: name.to_owned(),
                mime: mime.to_owned(),
            });
            let params = WriteParams {
                upload_id: upload_id.clone(),
                data,
                end,
            };
            let written = connection.request::<AttachmentsWrite>(&params)?;
            if last {
                return written.attachment.ok_or_else(|| {
                    ClientError::Json(serde_json::Error::custom(
                        "the host named no attachment for an upload's last piece",
                    ))
                });
            }
        }
    }

    /// Writes the attachment `file` into `into` as the host reads it back, piece by piece.
    /// Blocks like [`Self::upload`].
    pub fn download(&self, file: &str, into: &mut dyn Write) -> Result<(), ClientError> {
        let mut offset = 0;
        loop {
            let at = ReadParams {
                file: file.to_owned(),
                offset,
            };
            let piece = self.request::<AttachmentsRead>(&at)?;
            into.write_all(&piece.data)?;
            if piece.end {
                return Ok(());
            }
            offset += u64::try_from(piece.data.len()).unwrap_or(u64::MAX);
        }
    }
}
