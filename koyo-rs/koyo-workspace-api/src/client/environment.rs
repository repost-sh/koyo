//! The client's calls about setting up a project's environment: its worktree on a server, the
//! Environment panel's **Save** (its follow is `follow`'s), and the saved branch taken by this
//! Mac.

use std::path::Path;

use koyo_gateway_wire::DeviceId;
use koyo_proto::workspace::v1 as pb;

use super::{Client, ClientError};
use crate::convert::{key_bytes, text};
use crate::model::{CreatedIn, Key, Ref, Signature, WorktreeId};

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
        let request = pb::SetUpEnvironmentRequest {
            key: Some(key.clone().into()),
            base: Some(base.into()),
            from: key_bytes(&from),
            files,
        };
        let created = self.call(request, |mut rpc, request| async move {
            rpc.set_up_environment(request).await
        })?;
        Ok(created.try_into()?)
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
        let request = pb::SaveEnvironmentRequest {
            project: text(project),
            worktree: worktree.0.clone(),
            to: key_bytes(&to),
            by: Some(by.into()),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.save_environment(request).await
        })?;
        Ok(())
    }

    /// Of an environment saved on the server `from`: has the host this client reaches take its
    /// branch `branch` of the project known by `key` from there.
    pub fn take_branch(&self, key: &Key, from: DeviceId, branch: &str) -> Result<(), ClientError> {
        let request = pb::TakeBranchRequest {
            key: Some(key.clone().into()),
            from: key_bytes(&from),
            branch: branch.to_owned(),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.take_branch(request).await
        })?;
        Ok(())
    }
}
