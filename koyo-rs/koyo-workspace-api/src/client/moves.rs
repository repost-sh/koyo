//! The client's calls of a move between hosts (`crate::moves`): the window's, of the host a
//! worktree is current on, and the source's, of the host the worktree moves to.

use std::path::Path;

use koyo_gateway_wire::DeviceId;
use koyo_proto::workspace::v1 as pb;

use super::{Client, ClientError};
use crate::convert::{key_bytes, text};
use crate::model::{Key, WorktreeId};
use crate::moves::{Asked, Checked, Coming, MoveId, Reception, Settled};

impl Client {
    /// What moving the worktree `worktree` of `project` would take, and how it would go to
    /// each other host of the pool; or why it can't be made.
    pub fn ask_move(&self, project: &Path, worktree: &WorktreeId) -> Result<Asked, ClientError> {
        let request = pb::AskMoveRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        let asked = self.call(request, |mut rpc, request| async move {
            rpc.ask_move(request).await
        })?;
        Ok(asked.try_into()?)
    }

    /// Moves the worktree `worktree` of `project` to `to`, with the ignored files `files` on a
    /// first arrival.
    pub fn start_move(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        to: DeviceId,
        files: Vec<String>,
    ) -> Result<MoveId, ClientError> {
        let request = pb::StartMoveRequest {
            project: text(project),
            worktree: worktree.0.clone(),
            to: key_bytes(&to),
            files,
        };
        let started = self.call(request, |mut rpc, request| async move {
            rpc.start_move(request).await
        })?;
        Ok(started.into())
    }

    /// Cancels the move of the worktree `worktree` of `project` while it waits.
    pub fn cancel_move(&self, project: &Path, worktree: &WorktreeId) -> Result<(), ClientError> {
        let request = pb::CancelMoveRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.cancel_move(request).await
        })?;
        Ok(())
    }

    /// Discards what changed in the host's parked copy of the worktree `worktree` of the project
    /// known by `key`.
    pub fn discard_parked_changes(
        &self,
        key: &Key,
        worktree: &WorktreeId,
    ) -> Result<(), ClientError> {
        let request = pb::DiscardParkedChangesRequest {
            key: Some(key.clone().into()),
            worktree: worktree.0.clone(),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.discard_parked_changes(request).await
        })?;
        Ok(())
    }

    /// Of a move to the host: how the worktree `worktree` of the project known by `key`, on
    /// `branch`, with an environment or not, would arrive there.
    pub fn check_move(
        &self,
        key: &Key,
        worktree: &WorktreeId,
        branch: &str,
        environment: bool,
    ) -> Result<Checked, ClientError> {
        let request = pb::CheckMoveRequest {
            key: Some(key.clone().into()),
            worktree: worktree.0.clone(),
            branch: branch.to_owned(),
            environment,
        };
        let checked = self.call(request, |mut rpc, request| async move {
            rpc.check_move(request).await
        })?;
        Ok(checked.try_into()?)
    }

    /// Of a move to the host: starts receiving what `coming` says.
    pub fn receive_move(&self, coming: Coming) -> Result<Reception, ClientError> {
        let request = pb::ReceiveMoveRequest::from(coming);
        let received = self.call(request, |mut rpc, request| async move {
            rpc.receive_move(request).await
        })?;
        Ok(received.try_into()?)
    }

    /// Of a move to the host: records the worktree current there.
    pub fn turn_over(&self, id: &MoveId) -> Result<(), ClientError> {
        let request = pb::TurnOverRequest {
            move_id: id.0.clone(),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.turn_over(request).await
        })?;
        Ok(())
    }

    /// Of a move to the host: ends it, whole or undone there.
    pub fn settle_move(
        &self,
        id: &MoveId,
        worktree: &WorktreeId,
        moves: u32,
    ) -> Result<Settled, ClientError> {
        let request = pb::SettleMoveRequest {
            move_id: id.0.clone(),
            worktree: worktree.0.clone(),
            moves,
        };
        let settled = self.call(request, |mut rpc, request| async move {
            rpc.settle_move(request).await
        })?;
        Ok(settled.into())
    }
}
