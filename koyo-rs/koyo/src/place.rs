//! What names a project and a worktree, and where a worktree is (`docs/hosts.md` H10). A project
//! is named by its key and a worktree by its id, both as their hosts' workspace services give
//! them, whatever host holds them; what the window keeps of either is kept by them. Where a
//! worktree is, on which host and in which folder there, is its seat: what runs somewhere goes
//! by it, which host's service, terminal daemon or agent host to reach, the folder a terminal or
//! a chat runs in, and git and the files on this machine. A leaf: it imports no module of the
//! app, so any of them may name a place.

use std::path::{Path, PathBuf};

use koyo_gateway_control::DeviceId;
pub use koyo_workspace_control::{Key, WorktreeId};
use koyo_workspace_control::{ContainerState, Moving};
use serde::{Deserialize, Serialize};

pub mod before;

/// A host: this machine, or another member of the pool by its key. This machine is never named by
/// its own key, which exists only while remote access is on and is a new one each time it's
/// turned on again (`docs/remote.md` 4). Written as the member's key, or as nothing for this
/// machine.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(from = "Option<DeviceId>", into = "Option<DeviceId>")]
pub enum HostId {
    #[default]
    This,
    Member(DeviceId),
}

impl HostId {
    pub fn is_this(&self) -> bool {
        *self == HostId::This
    }
}

impl From<Option<DeviceId>> for HostId {
    fn from(member: Option<DeviceId>) -> Self {
        member.map_or(HostId::This, HostId::Member)
    }
}

impl From<HostId> for Option<DeviceId> {
    fn from(host: HostId) -> Self {
        match host {
            HostId::This => None,
            HostId::Member(member) => Some(member),
        }
    }
}

/// Where a worktree is: its host, and its folder there. The same folder on two hosts is two
/// seats. A worktree is never named by it, only found by it (`WorktreeId`). Written as its
/// folder and, unless it's this machine, its host.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Seat {
    #[serde(default, skip_serializing_if = "HostId::is_this")]
    pub host: HostId,
    pub path: PathBuf,
}

impl Seat {
    /// The folder `path` on this machine.
    pub fn here(path: impl Into<PathBuf>) -> Self {
        Seat {
            host: HostId::This,
            path: path.into(),
        }
    }

    /// Its folder, if it's on this machine: what needs its files, git or a language server here
    /// (`docs/remote.md` 6.9).
    pub fn local(&self) -> Option<&Path> {
        self.host.is_this().then_some(self.path.as_path())
    }
}

/// What a test or a visual check, which reach no host's workspace service, name a project and a
/// worktree by, as a host would: by the seat, so the same one is always named the same.
#[cfg(any(test, feature = "visual-check"))]
impl Seat {
    /// The key of the project whose main checkout this is.
    pub fn stand_in_key(&self) -> Key {
        Key::Minted {
            id: self.stand_in_name(),
        }
    }

    /// The id of the worktree here.
    pub fn stand_in_id(&self) -> WorktreeId {
        WorktreeId(self.stand_in_name())
    }

    /// The project whose main checkout this is, as its host would list it.
    #[cfg(test)]
    pub fn stand_in_project(&self) -> koyo_workspace_control::Project {
        koyo_workspace_control::Project {
            path: self.path.clone(),
            key: self.stand_in_key(),
            name: self.stand_in_project_name(),
        }
    }

    /// What its host would call the project whose main checkout this is: its folder's name.
    pub fn stand_in_project_name(&self) -> String {
        koyo_git::repo_name(&self.path)
    }

    fn stand_in_name(&self) -> String {
        match self.host {
            HostId::This => self.path.display().to_string(),
            HostId::Member(member) => format!("{member}:{}", self.path.display()),
        }
    }
}

/// A worktree as a host lists it: by its id, its checkout there, how many times it moved between
/// hosts, its move from there while there's one to say (`docs/hosts.md` 3.2, 6.1), and its
/// container on a server (`docs/cloud.md` 6.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: WorktreeId,
    pub worktree: koyo_git::Worktree,
    pub moves: u32,
    pub moving: Option<Moving>,
    /// How its container stands, for a worktree in one; none for a folder.
    pub container: Option<ContainerState>,
}

impl koyo_workspace_control::current::Listed for Listed {
    fn id(&self) -> &WorktreeId {
        &self.id
    }

    fn moves(&self) -> u32 {
        self.moves
    }
}

impl Listed {
    /// The worktree `id`, checked out at `worktree`, that never moved and is in no container:
    /// what a test or a visual check, which read git themselves, list.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn unmoved(id: WorktreeId, worktree: koyo_git::Worktree) -> Self {
        Listed {
            id,
            worktree,
            moves: 0,
            moving: None,
            container: None,
        }
    }
}
