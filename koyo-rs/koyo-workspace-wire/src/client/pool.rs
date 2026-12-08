//! The client's calls about a project's worktrees on the pool's other hosts, besides a move: a
//! new worktree whose base another host reads (`docs/hosts.md` 6.4), with the ignored files it
//! takes along (`docs/cloud.md` C7), and a worktree's parked copies, which go when it's removed
//! (6.5).

use std::path::Path;

use koyo_gateway_wire::DeviceId;

use super::{Client, ClientError};
use crate::model::{CreatedIn, Key, Offered, Sending, Start, WorktreeId};
use crate::moves::{Copies, FetchId};
use crate::protocol::Request;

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
        self.call(Request::CreateWorktreeFrom {
            key: key.clone(),
            name: name.to_owned(),
            start,
            from,
            files,
        })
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
        self.call(Request::SendProject {
            key: key.clone(),
            to,
            fetch: fetch.clone(),
            files,
        })
    }

    /// The files git ignores in `project`'s main checkout that a new worktree in Cloud offers to
    /// take along.
    pub fn offered_files(&self, project: &Path) -> Result<Offered, ClientError> {
        self.call(Request::OfferedFiles {
            project: project.to_owned(),
        })
    }

    /// Which other hosts of the pool hold a parked copy of the worktree `worktree` of
    /// `project`, those online and those offline.
    pub fn worktree_copies(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Copies, ClientError> {
        self.call(Request::WorktreeCopies {
            project: project.to_owned(),
            worktree: worktree.clone(),
        })
    }

    /// Of a worktree removed elsewhere: removes the host's parked copy of it, and its branch
    /// when `delete_branch`.
    pub fn remove_parked(
        &self,
        key: &Key,
        worktree: &WorktreeId,
        delete_branch: bool,
    ) -> Result<(), ClientError> {
        self.call_for_effect(Request::RemoveParked {
            key: key.clone(),
            worktree: worktree.clone(),
            delete_branch,
        })
    }
}
