//! The calls of a move between hosts, and of a project's worktrees on the pool's other hosts
//! besides a move: a new worktree whose base another host reads, and a worktree's parked copies.

use std::sync::Arc;

use koyo_proto::workspace::v1 as pb;
use koyo_rpc::call::required;
use koyo_workspace_control::convert::{self, device, path, worktree_of};
use koyo_workspace_control::{Coming, Failure, FetchId, MoveId, WorktreeId};

use crate::service::Service;

pub fn ask_move(
    service: &Arc<Service>,
    request: pb::AskMoveRequest,
) -> Result<pb::AskMoveResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    Ok(service.ask_move(&project, &worktree)?.into())
}

pub fn start_move(
    service: &Arc<Service>,
    request: pb::StartMoveRequest,
) -> Result<pb::StartMoveResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    let to = device(&request.to)?;
    let started = service.start_move(&project, &worktree, to, request.files)?;
    Ok(started.into())
}

pub fn cancel_move(
    service: &Arc<Service>,
    request: pb::CancelMoveRequest,
) -> Result<pb::CancelMoveResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    service.cancel_move(&project, &worktree)?;
    Ok(pb::CancelMoveResponse {})
}

pub fn discard_parked_changes(
    service: &Arc<Service>,
    request: pb::DiscardParkedChangesRequest,
) -> Result<pb::DiscardParkedChangesResponse, Failure> {
    let key = convert::key(request.key)?;
    service.discard_parked_changes(&key, &WorktreeId(request.worktree))?;
    Ok(pb::DiscardParkedChangesResponse {})
}

pub fn remove_parked(
    service: &Arc<Service>,
    request: pb::RemoveParkedRequest,
) -> Result<pb::RemoveParkedResponse, Failure> {
    let key = convert::key(request.key)?;
    let worktree = WorktreeId(request.worktree);
    service.remove_parked(&key, &worktree, request.delete_branch)?;
    Ok(pb::RemoveParkedResponse {})
}

pub fn check_move(
    service: &Arc<Service>,
    request: pb::CheckMoveRequest,
) -> Result<pb::CheckMoveResponse, Failure> {
    let key = convert::key(request.key)?;
    let worktree = WorktreeId(request.worktree);
    let checked = service.check_move(&key, &worktree, (&request.branch, request.environment))?;
    Ok(checked.into())
}

pub fn receive_move(
    service: &Arc<Service>,
    request: pb::ReceiveMoveRequest,
) -> Result<pb::ReceiveMoveResponse, Failure> {
    let coming = Coming::try_from(request)?;
    Ok(service.receive_move(&coming)?.into())
}

pub fn turn_over(
    service: &Arc<Service>,
    request: pb::TurnOverRequest,
) -> Result<pb::TurnOverResponse, Failure> {
    service.turn_over(&MoveId(request.move_id))?;
    Ok(pb::TurnOverResponse {})
}

pub fn settle_move(
    service: &Arc<Service>,
    request: pb::SettleMoveRequest,
) -> Result<pb::SettleMoveResponse, Failure> {
    let id = MoveId(request.move_id);
    let worktree = WorktreeId(request.worktree);
    Ok(service.settle_move(&id, &worktree, request.moves)?.into())
}

pub fn list_worktree_copies(
    service: &Arc<Service>,
    request: pb::ListWorktreeCopiesRequest,
) -> Result<pb::ListWorktreeCopiesResponse, Failure> {
    let (project, worktree) = worktree_of(request.project, request.worktree);
    Ok(service.worktree_copies(&project, &worktree)?.into())
}

pub fn create_worktree_from(
    service: &Arc<Service>,
    request: pb::CreateWorktreeFromRequest,
) -> Result<pb::CreateWorktreeFromResponse, Failure> {
    let key = convert::key(request.key)?;
    let start = required(request.start, "what it starts from")?.try_into()?;
    let from = device(&request.from)?;
    let created = service.create_worktree_from(&key, request.name, start, (from, request.files))?;
    Ok(created.into())
}

pub fn send_project(
    service: &Arc<Service>,
    request: pb::SendProjectRequest,
) -> Result<pb::SendProjectResponse, Failure> {
    let key = convert::key(request.key)?;
    let to = device(&request.to)?;
    let sending = service.send_project(&key, to, &FetchId(request.fetch), &request.files)?;
    Ok(sending.into())
}

pub fn list_offered_files(
    service: &Arc<Service>,
    request: pb::ListOfferedFilesRequest,
) -> Result<pb::ListOfferedFilesResponse, Failure> {
    Ok(service.offered_files(&path(request.project))?.into())
}
