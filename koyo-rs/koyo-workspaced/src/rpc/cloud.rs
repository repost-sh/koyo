//! The calls about Cloud on the host: preparing it, a worktree's container, and a project's
//! environment.

use std::sync::Arc;

use koyo_proto::workspace::v1 as pb;
use koyo_rpc::call::required;
use koyo_workspace_control::Failure;
use koyo_workspace_control::convert::{self, device, worktree_of};

use crate::service::Service;

pub fn prepare_cloud(
    service: &Arc<Service>,
    _: pb::PrepareCloudRequest,
) -> Result<pb::PrepareCloudResponse, Failure> {
    service.prepare_cloud()?;
    Ok(pb::PrepareCloudResponse {})
}

pub fn restart_container(
    service: &Arc<Service>,
    request: pb::RestartContainerRequest,
) -> Result<pb::RestartContainerResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    service.restart_container(&project, &worktree)?;
    Ok(pb::RestartContainerResponse {})
}

pub fn try_container_again(
    service: &Arc<Service>,
    request: pb::TryContainerAgainRequest,
) -> Result<pb::TryContainerAgainResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    service.try_container_again(&project, &worktree)?;
    Ok(pb::TryContainerAgainResponse {})
}

pub fn set_up_environment(
    service: &Arc<Service>,
    request: pb::SetUpEnvironmentRequest,
) -> Result<pb::SetUpEnvironmentResponse, Failure> {
    let key = convert::key(request.key)?;
    let base = required(request.base, "the base")?.into();
    let from = device(&request.from)?;
    let created = service.set_up_environment(&key, base, (from, request.files))?;
    Ok(created.into())
}

pub fn save_environment(
    service: &Arc<Service>,
    request: pb::SaveEnvironmentRequest,
) -> Result<pb::SaveEnvironmentResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    let by = required(request.by, "whom the commit is by")?.try_into()?;
    let taker = service.taker(device(&request.to)?)?;
    service.save(&project, &worktree, by, taker)?;
    Ok(pb::SaveEnvironmentResponse {})
}

pub fn take_branch(
    service: &Arc<Service>,
    request: pb::TakeBranchRequest,
) -> Result<pb::TakeBranchResponse, Failure> {
    let key = convert::key(request.key)?;
    service.take_branch(&key, device(&request.from)?, &request.branch)?;
    Ok(pb::TakeBranchResponse {})
}
