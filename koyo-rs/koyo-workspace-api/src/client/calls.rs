//! The client's calls about the host's projects and their worktrees, and the host itself.

use std::path::Path;

use koyo_proto::workspace::v1 as pb;

use super::{Client, ClientError};
use crate::convert::text;
use crate::model::{
    Added, Bases, Facts, Inspected, Listing, Loss, Prefix, Project, Projects, Removed,
    Start, Worktree, WorktreeId,
};

impl Client {
    /// The host's projects, in order.
    pub fn projects(&self) -> Result<Vec<Project>, ClientError> {
        let listed = self.call(pb::ListProjectsRequest {}, |mut rpc, request| async move {
            rpc.list_projects(request).await
        })?;
        Ok(Projects::try_from(listed)?.projects)
    }

    /// Adds the repository `path` is in, by its main checkout.
    pub fn add_project(&self, path: &Path) -> Result<Added, ClientError> {
        let request = pb::AddProjectRequest { path: text(path) };
        let added = self.call(request, |mut rpc, request| async move {
            rpc.add_project(request).await
        })?;
        Ok(added.try_into()?)
    }

    /// Takes `project` off the host's projects; its files and worktrees stay.
    pub fn remove_project(&self, project: &Path) -> Result<(), ClientError> {
        let request = pb::RemoveProjectRequest {
            project: text(project),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.remove_project(request).await
        })?;
        Ok(())
    }

    pub fn worktrees(&self, project: &Path) -> Result<Listing, ClientError> {
        let request = pb::ListWorktreesRequest {
            project: text(project),
        };
        let listed = self.call(request, |mut rpc, request| async move {
            rpc.list_worktrees(request).await
        })?;
        Ok(listed.try_into()?)
    }

    /// What new worktrees of `project` start from, and what their branches go under, `prefix`
    /// naming it.
    pub fn branches(&self, project: &Path, prefix: Prefix) -> Result<Bases, ClientError> {
        let request = pb::ListBranchesRequest {
            project: text(project),
            prefix: Some(prefix.into()),
        };
        let listed = self.call(request, |mut rpc, request| async move {
            rpc.list_branches(request).await
        })?;
        Ok(listed.into())
    }

    /// Makes a worktree called `name` of `project` in the host's worktrees folder.
    pub fn create_worktree(
        &self,
        project: &Path,
        name: &str,
        start: Start,
    ) -> Result<Worktree, ClientError> {
        let request = pb::CreateWorktreeRequest {
            project: text(project),
            name: name.to_owned(),
            start: Some(start.into()),
        };
        let created = self.call(request, |mut rpc, request| async move {
            rpc.create_worktree(request).await
        })?;
        Ok(created.try_into()?)
    }

    /// What removing the worktree `worktree` of `project` would lose, and what runs in it.
    pub fn inspect_worktree(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Inspected, ClientError> {
        let request = pb::InspectWorktreeRequest {
            project: text(project),
            worktree: worktree.0.clone(),
        };
        let inspected = self.call(request, |mut rpc, request| async move {
            rpc.inspect_worktree(request).await
        })?;
        Ok(inspected.try_into()?)
    }

    /// Stops what runs in the worktree `worktree` of `project` and removes it, and its branch
    /// when `delete_branch`, as long as that loses no more than `loss`, what
    /// [`Client::inspect_worktree`] said.
    pub fn remove_worktree(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        loss: Loss,
        delete_branch: bool,
    ) -> Result<Removed, ClientError> {
        let request = pb::RemoveWorktreeRequest {
            project: text(project),
            worktree: worktree.0.clone(),
            loss: Some(loss.into()),
            delete_branch,
        };
        let removed = self.call(request, |mut rpc, request| async move {
            rpc.remove_worktree(request).await
        })?;
        Ok(removed.into())
    }

    pub fn facts(&self) -> Result<Facts, ClientError> {
        let facts = self.call(pb::GetHostFactsRequest {}, |mut rpc, request| async move {
            rpc.get_host_facts(request).await
        })?;
        Ok(facts.try_into()?)
    }

    /// Prepares the host for Cloud again from its start: **Try Again**.
    pub fn prepare_cloud(&self) -> Result<(), ClientError> {
        self.call(pb::PrepareCloudRequest {}, |mut rpc, request| async move {
            rpc.prepare_cloud(request).await
        })?;
        Ok(())
    }

    /// Puts new worktrees in `dir`, or in the host's default with none.
    pub fn set_worktrees_dir(&self, dir: Option<&Path>) -> Result<(), ClientError> {
        let request = pb::SetWorktreesDirRequest {
            dir: dir.map(text),
        };
        self.call(request, |mut rpc, request| async move {
            rpc.set_worktrees_dir(request).await
        })?;
        Ok(())
    }
}
