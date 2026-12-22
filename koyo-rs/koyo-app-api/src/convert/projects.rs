//! The projects and their worktrees (`projects.proto`); a head and a branch as the workspace's.

use koyo_proto::app::v1 as pb;
use koyo_proto::workspace::v1 as ws;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::{all, given, read_all};
use crate::ops::project::{
    ProjectAddInput, ProjectInput, ProjectListOutput, ProjectMoveInput, ProjectOrder,
    ProjectOutput, ProjectRemoveOutput, SpaceInfo,
};
use crate::ops::shared::{Head, ProjectInfo, ProjectKey, WorktreeInfo};
use crate::ops::worktree::{
    Branch, NewWorktree, WorktreeBranchesInput, WorktreeBranchesOutput, WorktreeCreateInput,
    WorktreeCreateOutput, WorktreeDeleteInput, WorktreeDeleteOutput, WorktreeSelectInput,
    WorktreeSelectOutput,
};

impl From<Head> for ws::Head {
    fn from(value: Head) -> Self {
        ws::Head {
            kind: Some(match value {
                Head::Branch(branch) => ws::head::Kind::Branch(branch),
                Head::Detached(commit) => ws::head::Kind::Detached(commit),
            }),
        }
    }
}

impl TryFrom<ws::Head> for Head {
    type Error = Invalid;

    fn try_from(value: ws::Head) -> Result<Self, Invalid> {
        Ok(match required(value.kind, "what's checked out")? {
            ws::head::Kind::Branch(branch) => Head::Branch(branch),
            ws::head::Kind::Detached(commit) => Head::Detached(commit),
        })
    }
}

impl From<ProjectKey> for ws::Key {
    fn from(value: ProjectKey) -> Self {
        ws::Key {
            kind: Some(match value {
                ProjectKey::Remote { remote } => ws::key::Kind::Remote(remote),
                ProjectKey::Minted { id } => ws::key::Kind::Minted(id),
            }),
        }
    }
}

impl TryFrom<ws::Key> for ProjectKey {
    type Error = Invalid;

    fn try_from(value: ws::Key) -> Result<Self, Invalid> {
        Ok(match required(value.kind, "what the project is known by")? {
            ws::key::Kind::Remote(remote) => ProjectKey::Remote { remote },
            ws::key::Kind::Minted(id) => ProjectKey::Minted { id },
        })
    }
}

impl From<SpaceInfo> for pb::Space {
    fn from(value: SpaceInfo) -> Self {
        pb::Space {
            id: value.id,
            name: value.name,
            projects: all(value.projects),
        }
    }
}

impl TryFrom<pb::Space> for SpaceInfo {
    type Error = Invalid;

    fn try_from(value: pb::Space) -> Result<Self, Invalid> {
        Ok(SpaceInfo {
            id: value.id,
            name: value.name,
            projects: read_all(value.projects)?,
        })
    }
}

impl From<WorktreeInfo> for pb::Worktree {
    fn from(value: WorktreeInfo) -> Self {
        pb::Worktree {
            id: value.id,
            path: value.path,
            head: Some(value.head.into()),
            main: value.main,
            selected: value.selected,
            tabs: value.tabs,
            terminals: value.terminals,
        }
    }
}

impl TryFrom<pb::Worktree> for WorktreeInfo {
    type Error = Invalid;

    fn try_from(value: pb::Worktree) -> Result<Self, Invalid> {
        Ok(WorktreeInfo {
            id: value.id,
            path: value.path,
            head: required(value.head, "what's checked out")?.try_into()?,
            main: value.main,
            selected: value.selected,
            tabs: value.tabs,
            terminals: value.terminals,
        })
    }
}

impl From<ProjectInfo> for pb::Project {
    fn from(value: ProjectInfo) -> Self {
        pb::Project {
            path: value.path,
            name: value.name,
            selected: value.selected,
            error: value.error.unwrap_or_default(),
            worktrees: all(value.worktrees),
            key: Some(value.key.into()),
        }
    }
}

impl TryFrom<pb::Project> for ProjectInfo {
    type Error = Invalid;

    fn try_from(value: pb::Project) -> Result<Self, Invalid> {
        Ok(ProjectInfo {
            path: value.path,
            name: value.name,
            selected: value.selected,
            error: given(value.error),
            worktrees: read_all(value.worktrees)?,
            key: required(value.key, "what the project is known by")?.try_into()?,
        })
    }
}

impl From<ProjectListOutput> for pb::ListProjectsResponse {
    fn from(value: ProjectListOutput) -> Self {
        pb::ListProjectsResponse {
            projects: all(value.projects),
            spaces: all(value.spaces),
            shown_space: value.shown_space,
        }
    }
}

impl TryFrom<pb::ListProjectsResponse> for ProjectListOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListProjectsResponse) -> Result<Self, Invalid> {
        Ok(ProjectListOutput {
            projects: read_all(value.projects)?,
            spaces: read_all(value.spaces)?,
            shown_space: value.shown_space,
        })
    }
}

impl From<ProjectListOutput> for pb::FollowProjectsResponse {
    fn from(value: ProjectListOutput) -> Self {
        pb::FollowProjectsResponse {
            projects: all(value.projects),
            spaces: all(value.spaces),
            shown_space: value.shown_space,
        }
    }
}

impl TryFrom<pb::FollowProjectsResponse> for ProjectListOutput {
    type Error = Invalid;

    fn try_from(value: pb::FollowProjectsResponse) -> Result<Self, Invalid> {
        Ok(ProjectListOutput {
            projects: read_all(value.projects)?,
            spaces: read_all(value.spaces)?,
            shown_space: value.shown_space,
        })
    }
}

impl TryFrom<ProjectAddInput> for pb::AddProjectRequest {
    type Error = Invalid;

    fn try_from(value: ProjectAddInput) -> Result<Self, Invalid> {
        Ok(pb::AddProjectRequest {
            path: value.path,
            select: Some(value.select),
        })
    }
}

impl TryFrom<pb::AddProjectRequest> for ProjectAddInput {
    type Error = Invalid;

    fn try_from(value: pb::AddProjectRequest) -> Result<Self, Invalid> {
        Ok(ProjectAddInput {
            path: value.path,
            select: value.select.unwrap_or_default(),
        })
    }
}

said_as!(ProjectOutput.project => project in AddProjectResponse, SelectProjectResponse);

said_as!(ProjectInput { project } in SelectProjectRequest, RemoveProjectRequest);

impl From<ProjectRemoveOutput> for pb::RemoveProjectResponse {
    fn from(value: ProjectRemoveOutput) -> Self {
        pb::RemoveProjectResponse {
            path: value.removed,
        }
    }
}

impl TryFrom<pb::RemoveProjectResponse> for ProjectRemoveOutput {
    type Error = Invalid;

    fn try_from(value: pb::RemoveProjectResponse) -> Result<Self, Invalid> {
        Ok(ProjectRemoveOutput {
            removed: value.path,
        })
    }
}

impl TryFrom<ProjectMoveInput> for pb::MoveProjectRequest {
    type Error = Invalid;

    fn try_from(value: ProjectMoveInput) -> Result<Self, Invalid> {
        Ok(pb::MoveProjectRequest {
            project: value.project,
            to: value.to,
        })
    }
}

impl TryFrom<pb::MoveProjectRequest> for ProjectMoveInput {
    type Error = Invalid;

    fn try_from(value: pb::MoveProjectRequest) -> Result<Self, Invalid> {
        Ok(ProjectMoveInput {
            project: value.project,
            to: value.to,
        })
    }
}

impl From<ProjectOrder> for pb::MoveProjectResponse {
    fn from(value: ProjectOrder) -> Self {
        pb::MoveProjectResponse {
            projects: value.projects,
        }
    }
}

impl TryFrom<pb::MoveProjectResponse> for ProjectOrder {
    type Error = Invalid;

    fn try_from(value: pb::MoveProjectResponse) -> Result<Self, Invalid> {
        Ok(ProjectOrder {
            projects: value.projects,
        })
    }
}

impl TryFrom<WorktreeBranchesInput> for pb::ListBranchesRequest {
    type Error = Invalid;

    fn try_from(value: WorktreeBranchesInput) -> Result<Self, Invalid> {
        Ok(pb::ListBranchesRequest {
            project: value.project.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ListBranchesRequest> for WorktreeBranchesInput {
    type Error = Invalid;

    fn try_from(value: pb::ListBranchesRequest) -> Result<Self, Invalid> {
        Ok(WorktreeBranchesInput {
            project: given(value.project),
        })
    }
}

impl From<Branch> for ws::Ref {
    fn from(value: Branch) -> Self {
        match value.name.split_once('/').filter(|_| value.remote) {
            Some((remote, branch)) => ws::Ref {
                branch: branch.to_owned(),
                remote: Some(remote.to_owned()),
            },
            None => ws::Ref {
                branch: value.name,
                remote: None,
            },
        }
    }
}

impl From<WorktreeBranchesOutput> for pb::ListBranchesResponse {
    fn from(value: WorktreeBranchesOutput) -> Self {
        let current = (value.branches.iter())
            .find(|branch| branch.current)
            .map(|branch| branch.name.clone())
            .unwrap_or_default();
        pb::ListBranchesResponse {
            branches: all(value.branches),
            current,
            default_base: value.default_base,
            prefix: value.prefix,
            worktrees_dir: value.worktrees_dir,
        }
    }
}

impl TryFrom<pb::ListBranchesResponse> for WorktreeBranchesOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListBranchesResponse) -> Result<Self, Invalid> {
        let current = value.current;
        Ok(WorktreeBranchesOutput {
            branches: (value.branches.into_iter())
                .map(|branch| match branch.remote {
                    Some(remote) => Branch {
                        name: format!("{remote}/{}", branch.branch),
                        remote: true,
                        current: false,
                    },
                    None => Branch {
                        current: branch.branch == current,
                        name: branch.branch,
                        remote: false,
                    },
                })
                .collect(),
            default_base: value.default_base,
            prefix: value.prefix,
            worktrees_dir: value.worktrees_dir,
        })
    }
}

impl TryFrom<WorktreeCreateInput> for pb::CreateWorktreeRequest {
    type Error = Invalid;

    fn try_from(value: WorktreeCreateInput) -> Result<Self, Invalid> {
        Ok(pb::CreateWorktreeRequest {
            project: value.project.unwrap_or_default(),
            name: value.name,
            base: value.base.unwrap_or_default(),
            existing: value.existing.unwrap_or_default(),
            select: Some(value.select),
        })
    }
}

impl TryFrom<pb::CreateWorktreeRequest> for WorktreeCreateInput {
    type Error = Invalid;

    fn try_from(value: pb::CreateWorktreeRequest) -> Result<Self, Invalid> {
        Ok(WorktreeCreateInput {
            project: given(value.project),
            name: value.name,
            base: given(value.base),
            existing: given(value.existing),
            select: value.select.unwrap_or_default(),
        })
    }
}

impl From<WorktreeCreateOutput> for pb::CreateWorktreeResponse {
    fn from(value: WorktreeCreateOutput) -> Self {
        pb::CreateWorktreeResponse {
            path: value.worktree.path,
            branch: value.worktree.branch,
        }
    }
}

impl TryFrom<pb::CreateWorktreeResponse> for WorktreeCreateOutput {
    type Error = Invalid;

    fn try_from(value: pb::CreateWorktreeResponse) -> Result<Self, Invalid> {
        Ok(WorktreeCreateOutput {
            worktree: NewWorktree {
                path: value.path,
                branch: value.branch,
            },
        })
    }
}

impl TryFrom<WorktreeSelectInput> for pb::SelectWorktreeRequest {
    type Error = Invalid;

    fn try_from(value: WorktreeSelectInput) -> Result<Self, Invalid> {
        Ok(pb::SelectWorktreeRequest {
            worktree: value.worktree,
            project: value.project.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::SelectWorktreeRequest> for WorktreeSelectInput {
    type Error = Invalid;

    fn try_from(value: pb::SelectWorktreeRequest) -> Result<Self, Invalid> {
        Ok(WorktreeSelectInput {
            worktree: value.worktree,
            project: given(value.project),
        })
    }
}

impl From<WorktreeSelectOutput> for pb::SelectWorktreeResponse {
    fn from(value: WorktreeSelectOutput) -> Self {
        pb::SelectWorktreeResponse {
            project: value.project,
            worktree: Some(value.worktree.into()),
        }
    }
}

impl TryFrom<pb::SelectWorktreeResponse> for WorktreeSelectOutput {
    type Error = Invalid;

    fn try_from(value: pb::SelectWorktreeResponse) -> Result<Self, Invalid> {
        Ok(WorktreeSelectOutput {
            project: value.project,
            worktree: required(value.worktree, "the worktree")?.try_into()?,
        })
    }
}

impl TryFrom<WorktreeDeleteInput> for pb::DeleteWorktreeRequest {
    type Error = Invalid;

    fn try_from(value: WorktreeDeleteInput) -> Result<Self, Invalid> {
        Ok(pb::DeleteWorktreeRequest {
            worktree: value.worktree,
            force: value.force.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::DeleteWorktreeRequest> for WorktreeDeleteInput {
    type Error = Invalid;

    fn try_from(value: pb::DeleteWorktreeRequest) -> Result<Self, Invalid> {
        Ok(WorktreeDeleteInput {
            worktree: value.worktree,
            force: given(value.force),
        })
    }
}

impl From<WorktreeDeleteOutput> for pb::DeleteWorktreeResponse {
    fn from(value: WorktreeDeleteOutput) -> Self {
        pb::DeleteWorktreeResponse {
            path: value.deleted,
            branch: value.branch.unwrap_or_default(),
        }
    }
}

impl TryFrom<pb::DeleteWorktreeResponse> for WorktreeDeleteOutput {
    type Error = Invalid;

    fn try_from(value: pb::DeleteWorktreeResponse) -> Result<Self, Invalid> {
        Ok(WorktreeDeleteOutput {
            deleted: value.path,
            branch: given(value.branch),
        })
    }
}
