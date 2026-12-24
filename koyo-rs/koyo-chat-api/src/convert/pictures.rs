//! A chat's pictures as the host lists them.

use koyo_proto::chat::v1 as pb;
use koyo_rpc::call::Invalid;

use crate::client::Answer;
use crate::methods::ThreadParams;
use crate::model::Attachment;

impl From<ThreadParams> for pb::ListThreadPicturesRequest {
    fn from(params: ThreadParams) -> Self {
        pb::ListThreadPicturesRequest {
            thread_id: params.thread_id.0,
        }
    }
}

impl TryFrom<pb::ListThreadPicturesResponse> for Answer<Vec<Attachment>> {
    type Error = Invalid;

    fn try_from(wire: pb::ListThreadPicturesResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(
            wire.pictures.into_iter().map(Into::into).collect(),
        ))
    }
}
