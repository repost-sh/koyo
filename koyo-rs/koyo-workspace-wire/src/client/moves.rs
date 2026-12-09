//! The client's calls of a move between hosts (`crate::moves`): the window's, of the host a
//! worktree is current on, and the source's, of the host the worktree moves to.

use std::path::Path;

use koyo_gateway_wire::DeviceId;

use super::{Client, ClientError};
use crate::model::{Key, WorktreeId};
use crate::moves::{Asked, Checked, Coming, MoveId, Reception, Settled, Started};
use crate::protocol::Request;

impl Client {
    /// What moving the worktree `worktree` of `project` would take, and how it would go to
    /// each other host of the pool; or why it can't be made.
    pub fn ask_move(&self, project: &Path, worktree: &WorktreeId) -> Result<Asked, ClientError> {
        self.call(Request::AskMove {
            project: project.to_owned(),
            worktree: worktree.clone(),
        })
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
        let started: Started = self.call(Request::StartMove {
            project: project.to_owned(),
            worktree: worktree.clone(),
            to,
            files,
        })?;
        Ok(started.id)
    }

    /// Cancels the move of the worktree `worktree` of `project` while it waits.
    pub fn cancel_move(&self, project: &Path, worktree: &WorktreeId) -> Result<(), ClientError> {
        self.call_for_effect(Request::CancelMove {
            project: project.to_owned(),
            worktree: worktree.clone(),
        })
    }

    /// Discards what changed in the host's parked copy of the worktree `worktree` of the project
    /// known by `key`.
    pub fn discard_parked_changes(
        &self,
        key: &Key,
        worktree: &WorktreeId,
    ) -> Result<(), ClientError> {
        self.call_for_effect(Request::DiscardParkedChanges {
            key: key.clone(),
            worktree: worktree.clone(),
        })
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
        self.call(Request::CheckMove {
            key: key.clone(),
            worktree: worktree.clone(),
            branch: branch.to_owned(),
            environment,
        })
    }

    /// Of a move to the host: starts receiving what `coming` says.
    pub fn receive_move(&self, coming: Coming) -> Result<Reception, ClientError> {
        self.call(Request::ReceiveMove {
            coming: Box::new(coming),
        })
    }

    /// Of a move to the host: how receiving the move `id` stands, once receiving it ends or
    /// after a while it goes on.
    pub fn reception(&self, id: &MoveId) -> Result<Reception, ClientError> {
        self.call(Request::ReceptionOf { id: id.clone() })
    }

    /// Of a move to the host: records the worktree current there.
    pub fn turn_over(&self, id: &MoveId) -> Result<(), ClientError> {
        self.call_for_effect(Request::TurnOver { id: id.clone() })
    }

    /// Of a move to the host: ends it, whole or undone there.
    pub fn settle_move(
        &self,
        id: &MoveId,
        worktree: &WorktreeId,
        moves: u32,
    ) -> Result<Settled, ClientError> {
        self.call(Request::SettleMove {
            id: id.clone(),
            worktree: worktree.clone(),
            moves,
        })
    }
}
