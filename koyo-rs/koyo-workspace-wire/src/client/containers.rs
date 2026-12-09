//! The client's calls about a worktree's container on a server (`docs/cloud.md` 3.5, 6.1):
//! **Restart Container**, and **Try Again** after a step of its making failed.

use std::path::Path;

use super::{Client, ClientError};
use crate::model::WorktreeId;
use crate::protocol::Request;

impl Client {
    /// Stops and starts the container of the worktree `worktree` of `project`.
    pub fn restart_container(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(), ClientError> {
        self.call_for_effect(Request::RestartContainer {
            project: project.to_owned(),
            worktree: worktree.clone(),
        })
    }

    /// Takes the making of the container of the worktree `worktree` of `project` from the step
    /// that failed, or runs its start again after one that failed.
    pub fn try_container_again(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(), ClientError> {
        self.call_for_effect(Request::TryContainerAgain {
            project: project.to_owned(),
            worktree: worktree.clone(),
        })
    }
}
