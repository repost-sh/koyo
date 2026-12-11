//! The client's calls about setting up a project's environment (`docs/cloud.md` 4.2): its
//! worktree on a server, the Environment panel's follow and **Save**, and the saved branch taken
//! by this Mac.

use std::path::Path;

use koyo_gateway_wire::DeviceId;

use super::{Client, ClientError};
use crate::model::{CreatedIn, Key, Ref, Signature, WorktreeId};
use crate::protocol::Request;

impl Client {
    /// Makes the worktree an agent sets up the environment of the project known by `key` in, on
    /// [`crate::ENVIRONMENT_BRANCH`] from `base`, read on the host `from`, with `files`, ignored
    /// files of the project's main checkout there.
    pub fn set_up_environment(
        &self,
        key: &Key,
        base: Ref,
        from: DeviceId,
        files: Vec<String>,
    ) -> Result<CreatedIn, ClientError> {
        self.call(Request::SetUpEnvironment {
            key: key.clone(),
            base,
            from,
            files,
        })
    }

    /// Follows the environment the checkout of the worktree `worktree` of `project` has:
    /// [`super::Notice::Environment`] with what it has now, as soon as it's read, then each time
    /// it or its save changes, for as long as this connection lasts.
    pub fn follow_environment(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(), ClientError> {
        self.call_for_effect(Request::FollowEnvironment {
            project: project.to_owned(),
            worktree: worktree.clone(),
        })
    }

    /// Saves the environment the checkout of the worktree `worktree` of `project` has, its
    /// commit by `by`, its branch then taken by the host `to`: **Save**.
    pub fn save_environment(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        to: DeviceId,
        by: Signature,
    ) -> Result<(), ClientError> {
        self.call_for_effect(Request::SaveEnvironment {
            project: project.to_owned(),
            worktree: worktree.clone(),
            to,
            by,
        })
    }

    /// Of an environment saved on the server `from`: has the host this client reaches take its
    /// branch `branch` of the project known by `key` from there.
    pub fn take_branch(&self, key: &Key, from: DeviceId, branch: &str) -> Result<(), ClientError> {
        self.call_for_effect(Request::TakeBranch {
            key: key.clone(),
            from,
            branch: branch.to_owned(),
        })
    }
}
