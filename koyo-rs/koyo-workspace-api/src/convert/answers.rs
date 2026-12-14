//! The answers of the calls about the host's projects and their worktrees, and the host itself,
//! as their responses say them.

use koyo_proto::workspace::v1 as pb;

use super::model::{read_terminals, read_worktrees, system, system_number, terminals, worktrees};
use super::{Invalid, path, required, text};
use crate::model::{
    Added, Bases, CreatedIn, Facts, Inspected, Listing, Offered, Project, Projects, Removed,
    Sending, Worktree,
};

/// Projects as the wire carries them.
fn projects(projects: Vec<Project>) -> Vec<pb::Project> {
    projects.into_iter().map(Into::into).collect()
}

/// Projects the wire carried.
fn read_projects(projects: Vec<pb::Project>) -> Result<Vec<Project>, Invalid> {
    projects.into_iter().map(TryInto::try_into).collect()
}

/// The conversions of `value` and each response `wire` that says it as its fields alone, as a
/// call lists it and as a follow hears it: each field goes into the wire by `into` and comes out
/// of it by `read`.
macro_rules! said_as {
    ($value:ident $fields:tt in $($wire:ident),+) => {
        $(said_as!(@one $value $fields $wire);)+
    };
    (@one $value:ident { $($field:ident: $into:expr, $read:expr);+ } $wire:ident) => {
        impl From<$value> for pb::$wire {
            fn from(value: $value) -> Self {
                pb::$wire {
                    $($field: ($into)(value.$field)),+
                }
            }
        }

        impl TryFrom<pb::$wire> for $value {
            type Error = Invalid;

            fn try_from(wire: pb::$wire) -> Result<Self, Invalid> {
                Ok($value {
                    $($field: ($read)(wire.$field)?),+
                })
            }
        }
    };
}

said_as!(Projects { projects: projects, read_projects } in ListProjectsResponse, FollowProjectsResponse);

said_as!(
    Listing {
        worktrees: worktrees, read_worktrees;
        user: std::convert::identity, Ok::<_, Invalid>
    } in ListWorktreesResponse, FollowWorktreesResponse
);

impl From<Added> for pb::AddProjectResponse {
    fn from(added: Added) -> Self {
        pb::AddProjectResponse {
            project: Some(added.project.into()),
            worktrees: worktrees(added.worktrees),
            user: added.user,
        }
    }
}

impl TryFrom<pb::AddProjectResponse> for Added {
    type Error = Invalid;

    fn try_from(added: pb::AddProjectResponse) -> Result<Self, Invalid> {
        Ok(Added {
            project: required(added.project, "the project added")?.try_into()?,
            worktrees: read_worktrees(added.worktrees)?,
            user: added.user,
        })
    }
}

impl From<Bases> for pb::ListBranchesResponse {
    fn from(bases: Bases) -> Self {
        pb::ListBranchesResponse {
            branches: bases.branches.into_iter().map(Into::into).collect(),
            default_base: bases.default.map(Into::into),
            prefix: bases.prefix,
            environments: bases.environments.into_iter().map(Into::into).collect(),
            folder: text(&bases.folder),
        }
    }
}

impl From<pb::ListBranchesResponse> for Bases {
    fn from(bases: pb::ListBranchesResponse) -> Self {
        Bases {
            branches: bases.branches.into_iter().map(Into::into).collect(),
            default: bases.default_base.map(Into::into),
            prefix: bases.prefix,
            environments: bases.environments.into_iter().map(Into::into).collect(),
            folder: path(bases.folder),
        }
    }
}

impl From<Worktree> for pb::CreateWorktreeResponse {
    fn from(created: Worktree) -> Self {
        pb::CreateWorktreeResponse {
            worktree: Some(created.into()),
        }
    }
}

impl TryFrom<pb::CreateWorktreeResponse> for Worktree {
    type Error = Invalid;

    fn try_from(created: pb::CreateWorktreeResponse) -> Result<Self, Invalid> {
        required(created.worktree, "the worktree made")?.try_into()
    }
}

impl From<CreatedIn> for pb::CreateWorktreeFromResponse {
    fn from(created: CreatedIn) -> Self {
        pb::CreateWorktreeFromResponse {
            project: Some(created.project.into()),
            worktree: Some(created.worktree.into()),
        }
    }
}

impl TryFrom<pb::CreateWorktreeFromResponse> for CreatedIn {
    type Error = Invalid;

    fn try_from(created: pb::CreateWorktreeFromResponse) -> Result<Self, Invalid> {
        created_in(created.project, created.worktree)
    }
}

impl From<CreatedIn> for pb::SetUpEnvironmentResponse {
    fn from(created: CreatedIn) -> Self {
        pb::SetUpEnvironmentResponse {
            project: Some(created.project.into()),
            worktree: Some(created.worktree.into()),
        }
    }
}

impl TryFrom<pb::SetUpEnvironmentResponse> for CreatedIn {
    type Error = Invalid;

    fn try_from(created: pb::SetUpEnvironmentResponse) -> Result<Self, Invalid> {
        created_in(created.project, created.worktree)
    }
}

/// A worktree made in a project the wire carried, both of which it must have.
fn created_in(
    project: Option<pb::Project>,
    worktree: Option<pb::Worktree>,
) -> Result<CreatedIn, Invalid> {
    Ok(CreatedIn {
        project: required(project, "the worktree's project")?.try_into()?,
        worktree: required(worktree, "the worktree made")?.try_into()?,
    })
}

impl From<Sending> for pb::SendProjectResponse {
    fn from(sending: Sending) -> Self {
        pb::SendProjectResponse {
            name: sending.name,
            origin: sending.origin,
            identity: sending.identity.map(Into::into),
        }
    }
}

impl From<pb::SendProjectResponse> for Sending {
    fn from(sending: pb::SendProjectResponse) -> Self {
        Sending {
            name: sending.name,
            origin: sending.origin,
            identity: sending.identity.map(Into::into),
        }
    }
}

impl From<Offered> for pb::ListOfferedFilesResponse {
    fn from(offered: Offered) -> Self {
        pb::ListOfferedFilesResponse {
            files: offered.files.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<pb::ListOfferedFilesResponse> for Offered {
    fn from(offered: pb::ListOfferedFilesResponse) -> Self {
        Offered {
            files: offered.files.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<Inspected> for pb::InspectWorktreeResponse {
    fn from(inspected: Inspected) -> Self {
        pb::InspectWorktreeResponse {
            loss: Some(inspected.loss.into()),
            terminals: terminals(inspected.terminals),
        }
    }
}

impl TryFrom<pb::InspectWorktreeResponse> for Inspected {
    type Error = Invalid;

    fn try_from(inspected: pb::InspectWorktreeResponse) -> Result<Self, Invalid> {
        Ok(Inspected {
            loss: required(inspected.loss, "the loss")?.try_into()?,
            terminals: read_terminals(inspected.terminals)?,
        })
    }
}

impl From<Removed> for pb::RemoveWorktreeResponse {
    fn from(removed: Removed) -> Self {
        pb::RemoveWorktreeResponse {
            branch_kept: removed.branch_kept,
        }
    }
}

impl From<pb::RemoveWorktreeResponse> for Removed {
    fn from(removed: pb::RemoveWorktreeResponse) -> Self {
        Removed {
            branch_kept: removed.branch_kept,
        }
    }
}

impl From<Facts> for pb::GetHostFactsResponse {
    fn from(facts: Facts) -> Self {
        pb::GetHostFactsResponse {
            home: text(&facts.home),
            shell: text(&facts.shell),
            data_dir: text(&facts.data_dir),
            worktrees_dir: text(&facts.worktrees_dir),
            worktrees_dir_chosen: facts.worktrees_dir_chosen,
            waits_for_login: facts.waits_for_login,
            git: facts.git,
            system: system_number(facts.system),
            cloud: Some(facts.cloud.into()),
        }
    }
}

impl TryFrom<pb::GetHostFactsResponse> for Facts {
    type Error = Invalid;

    fn try_from(facts: pb::GetHostFactsResponse) -> Result<Self, Invalid> {
        Ok(Facts {
            home: path(facts.home),
            shell: path(facts.shell),
            data_dir: path(facts.data_dir),
            worktrees_dir: path(facts.worktrees_dir),
            worktrees_dir_chosen: facts.worktrees_dir_chosen,
            waits_for_login: facts.waits_for_login,
            git: facts.git,
            system: system(facts.system)?,
            cloud: required(facts.cloud, "Cloud on the host")?.try_into()?,
        })
    }
}
