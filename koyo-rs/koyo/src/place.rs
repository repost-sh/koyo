//! Where a worktree is: on which host, and in which folder there (`docs/remote.md` 6.1). The same
//! folder on two hosts is two worktrees, and a project is its main checkout's. A leaf: it imports
//! no module of the app, so any of them may name a place.

use std::path::{Path, PathBuf};

use koyo_gateway_control::DeviceId;
use serde::{Deserialize, Serialize};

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

/// A worktree, by its host and its folder there. Written as its folder alone on this machine, and
/// as `{"host", "path"}` on another, so what was written before hosts reads as this machine's.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct WorktreeId {
    pub host: HostId,
    pub path: PathBuf,
}

impl WorktreeId {
    /// The worktree at `path` on this machine.
    pub fn here(path: impl Into<PathBuf>) -> Self {
        WorktreeId {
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

/// How a [`WorktreeId`] is written.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Here(PathBuf),
    On { host: DeviceId, path: PathBuf },
}

impl From<Written> for WorktreeId {
    fn from(written: Written) -> Self {
        match written {
            Written::Here(path) => WorktreeId::here(path),
            Written::On { host, path } => WorktreeId {
                host: HostId::Member(host),
                path,
            },
        }
    }
}

impl From<WorktreeId> for Written {
    fn from(id: WorktreeId) -> Self {
        match id.host {
            HostId::This => Written::Here(id.path),
            HostId::Member(host) => Written::On {
                host,
                path: id.path,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_here_is_written_as_its_folder_and_one_on_a_member_with_its_host() {
        let member = DeviceId::from_bytes([7; 32]);
        let here = WorktreeId::here("/src/app");
        let there = WorktreeId {
            host: HostId::Member(member),
            path: "/src/app".into(),
        };
        let written = serde_json::to_value([&here, &there]).unwrap();
        let expected = serde_json::json!([
            "/src/app",
            { "host": member.to_string(), "path": "/src/app" },
        ]);
        assert_eq!(written, expected);
        let read: Vec<WorktreeId> = serde_json::from_value(written).unwrap();
        assert_eq!(read, [here.clone(), there.clone()]);
        assert_eq!(here.local(), Some(Path::new("/src/app")));
        assert_eq!(there.local(), None);
    }
}
