//! The client's calls about a project's worktrees on the pool's other hosts, besides a move: a
//! new worktree whose base another host reads, with the ignored files it takes along, and a
//! worktree's parked copies, which go when it's removed.

use std::path::Path;

use koyo_gateway_wire::DeviceId;
use koyo_proto::workspace::v1 as pb;

use super::{Client, ClientError};
use crate::convert::{key_bytes, text};
use crate::model::{CreatedIn, Key, Offered, Sending, Start, WorktreeId};
use crate::moves::{Copies, FetchId};

impl Client {
    /// Makes a worktree called `name` of the project known by `key` on the host, its base read
    /// on the host `from`, with `files`, ignored files of the project's main checkout there.
    pub fn create_worktree_from(
        &self,
        key: &Key,
        name: &str,
        start: Start,
        from: DeviceId,
        files: Vec<String>,
    ) -> Result<CreatedIn, ClientError> {
        let request = pb::CreateWorktreeFromRequest {
            key: Some(key.clone().into()),
            name: name.to_owned(),
            start: Some(start.into()),
            from: key_bytes(&from),
            files,
        };
        let created = self.call(request, |mut rpc, request| async move {
            rpc.create_worktree_from(request).await
        })?;
        Ok(created.try_into()?)
    }

    /// Of a new worktree on the host `to`: has the host this client reaches send `to` the
    /// commits of the project known by `key`, with `files`, ignored files of its main checkout
    /// there, over the connection of the fetch `fetch`.
    pub fn send_project(
        &self,
        key: &Key,
        to: DeviceId,
        fetch: &FetchId,
        files: Vec<String>,
    ) -> Result<Sending, ClientError> {
        let request = pb::SendProjectRequest {
            key: Some(key.clone().into()),
            to: key_bytes(&to),
            fetch: fetch.0.clone(),
            files,
        };
        let sending = self.call(request, |mut rpc, request| async move {
            rpc.send_project(request).await
        })?;
        Ok(sending.into())
    }

    /// The files git ignores in `project`'s main checkout that a new worktree in Cloud offers to
    /// take along.
    pub fn offered_files(&self, project: &Path) -> Result<Offered, ClientError> {
        let request = pb::ListOfferedFilesRequest {
            project: text(project),
        };
        let offered = self.call(request, |mut rpc, request| async move {
            rpc.list_offered_files(request).await
        })?;
        Ok(offered.into())
    }

    /// Which other hosts of the pool hold a parked copy of the worktree `worktree` of
    /// `project`, those online and those offline.
    pub fn worktree_copies(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Copies, ClientError> {
        let request = pb::ListWorktreeCopiesRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        let copies = self.call(request, |mut rpc, request| async move {
            rpc.list_worktree_copies(request).await
        })?;
        Ok(copies.try_into()?)
    }

    /// Of a worktree removed elsewhere: removes the host's parked copy of it, and its branch
    /// when `delete_branch`.
    pub fn remove_parked(
        &self,
        key: &Key,
        worktree: &WorktreeId,
        delete_branch: bool,
    ) -> Result<(), ClientError> {
        let request = pb::RemoveParkedRequest {
            key: Some(key.clone().into()),
            worktree: worktree.0.clone(),
            delete_branch,
        };
        self.call(request, |mut rpc, request| async move {
            rpc.remove_parked(request).await
        })?;
        Ok(())
    }
}
