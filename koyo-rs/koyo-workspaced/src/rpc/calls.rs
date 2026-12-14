//! The calls about the host's projects and their worktrees, and the host itself.

use std::sync::Arc;

use koyo_proto::workspace::v1 as pb;
use koyo_rpc::call::required;
use koyo_workspace_control::Failure;
use koyo_workspace_control::convert::{path, worktree_of};

use crate::service::Service;
use crate::wire;

pub fn list_projects(service: &Arc<Service>) -> pb::ListProjectsResponse {
    wire::projects(service.store.lock().projects()).into()
}

pub fn add_project(
    service: &Arc<Service>,
    request: pb::AddProjectRequest,
) -> Result<pb::AddProjectResponse, Failure> {
    Ok(service.add_project(&path(request.path))?.into())
}

pub fn remove_project(
    service: &Arc<Service>,
    request: pb::RemoveProjectRequest,
) -> Result<pb::RemoveProjectResponse, Failure> {
    service.remove_project(&path(request.project))?;
    Ok(pb::RemoveProjectResponse {})
}

pub fn list_worktrees(
    service: &Arc<Service>,
    request: pb::ListWorktreesRequest,
) -> Result<pb::ListWorktreesResponse, Failure> {
    let project = path(request.project);
    service.listed(&project)?;
    Ok(service.list(&project)?.into())
}

pub fn list_branches(
    service: &Arc<Service>,
    request: pb::ListBranchesRequest,
) -> Result<pb::ListBranchesResponse, Failure> {
    let prefix = required(request.prefix, "the prefix")?.try_into()?;
    Ok(service.bases(&path(request.project), &prefix)?.into())
}

pub fn create_worktree(
    service: &Arc<Service>,
    request: pb::CreateWorktreeRequest,
) -> Result<pb::CreateWorktreeResponse, Failure> {
    let start = required(request.start, "what it starts from")?.try_into()?;
    let created = service.create_worktree(&path(request.project), request.name, start)?;
    Ok(created.into())
}

pub fn inspect_worktree(
    service: &Arc<Service>,
    request: pb::InspectWorktreeRequest,
) -> Result<pb::InspectWorktreeResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    Ok(service.inspect(&project, &worktree)?.into())
}

pub fn remove_worktree(
    service: &Arc<Service>,
    request: pb::RemoveWorktreeRequest,
) -> Result<pb::RemoveWorktreeResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    let loss = required(request.loss, "what it would lose")?.try_into()?;
    let removed = service.remove(&project, &worktree, loss, request.delete_branch)?;
    Ok(removed.into())
}

pub fn get_host_facts(service: &Arc<Service>) -> pb::GetHostFactsResponse {
    service.facts().into()
}

pub fn set_worktrees_dir(
    service: &Arc<Service>,
    request: pb::SetWorktreesDirRequest,
) -> Result<pb::SetWorktreesDirResponse, Failure> {
    service.set_worktrees_dir(request.dir.map(path))?;
    Ok(pb::SetWorktreesDirResponse {})
}
