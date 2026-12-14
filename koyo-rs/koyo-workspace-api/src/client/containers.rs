//! The client's calls about a worktree's container on a server: **Restart Container**, and **Try
//! Again** after a step of its making failed.

use std::path::Path;

use koyo_proto::workspace::v1 as pb;

use super::{Client, ClientError};
use crate::convert::text;
use crate::model::WorktreeId;

impl Client {
    /// Stops and starts the container of the worktree `worktree` of `project`.
    pub fn restart_container(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(), ClientError> {
        let request = pb::RestartContainerRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.restart_container(request).await
        })?;
        Ok(())
    }

    /// Takes the making of the container of the worktree `worktree` of `project` from the step
    /// that failed, or runs its start again after one that failed.
    pub fn try_container_again(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(), ClientError> {
        let request = pb::TryContainerAgainRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.try_container_again(request).await
        })?;
        Ok(())
    }
}
