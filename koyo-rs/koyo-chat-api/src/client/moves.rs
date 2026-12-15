//! A move's hold of a worktree's chats and their hand-over, as the workspace service asks them of
//! the host the worktree leaves: each a stream of its own (`HoldFolder`, `HandOver`).

use koyo_proto::chat::v1 as pb;
use tonic::Streaming;

use super::{Client, ClientError, within};
use crate::ids::ThreadId;
use crate::moves::{Handed, Holding};

/// The pieces of a hand-over under way, in order, read as they're wanted.
pub struct Pieces {
    stream: Streaming<pb::HandOverResponse>,
    release: String,
}

impl Pieces {
    /// The next piece; none after the last. Blocks until it comes.
    pub fn next_piece(&mut self) -> Result<Option<Handed>, ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        match runtime.block_on(self.stream.message()) {
            Ok(Some(handed)) => {
                let piece = koyo_rpc::call::required(handed.piece, "piece")?;
                Ok(Some(Handed::try_from(piece)?))
            }
            Ok(None) => Ok(None),
            Err(status) => Err(ClientError::of(&status, &self.release)),
        }
    }
}

impl Client {
    /// Holds the chats `holding` names for its move, once none is at work, waits on its person or
    /// runs a task in the background, telling `waits` which it waits for as that changes: whether
    /// it was taken, not when the move released it first. Waits as long as that takes.
    pub fn hold_folder(
        &self,
        holding: &Holding,
        mut waits: impl FnMut(Vec<ThreadId>),
    ) -> Result<bool, ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpcs = self.rpcs.clone();
        let request = self.request(pb::HoldFolderRequest::from(holding.clone()), None);
        let opened =
            runtime.block_on(within(async move { rpcs.moves.hold_folder(request).await }))?;
        let mut stream = opened
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        loop {
            let said = runtime.block_on(stream.message());
            match said.map_err(|status| ClientError::of(&status, &self.release))? {
                Some(pb::HoldFolderResponse {
                    kind: Some(pb::hold_folder_response::Kind::Held(held)),
                }) => return Ok(held),
                Some(pb::HoldFolderResponse {
                    kind: Some(pb::hold_folder_response::Kind::Waiting(waiting)),
                }) => waits(waiting.threads.into_iter().map(ThreadId).collect()),
                Some(pb::HoldFolderResponse { kind: None }) => {}
                None => return Err(ClientError::Closed),
            }
        }
    }

    /// The pieces of the chats `holding` names, which its move holds, from the first.
    pub fn hand_over(&self, holding: &Holding) -> Result<Pieces, ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpcs = self.rpcs.clone();
        let request = self.request(pb::HandOverRequest::from(holding.clone()), None);
        let opened =
            runtime.block_on(within(async move { rpcs.moves.hand_over(request).await }))?;
        let stream = opened
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        Ok(Pieces {
            stream,
            release: self.release.clone(),
        })
    }
}
