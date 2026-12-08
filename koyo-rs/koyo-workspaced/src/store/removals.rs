//! The worktrees removed here whose parked copies other hosts are still to be told to remove
//! (`removals.json`, `docs/hosts.md` 6.5): each with the hosts its record said hold one, and kept
//! until each of them was told, so a host offline when the worktree went is told when it's back.

use std::io;

use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{Key, WorktreeId};
use serde::{Deserialize, Serialize};

use koyo_gateway_control::kept;

use super::Store;

/// The file's whole content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovalsFile {
    #[serde(default)]
    pub removals: Vec<Removal>,
}

/// A worktree removed here, whose parked copies go too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    /// The project's key, which each host knows its repositories of the project by.
    pub key: Key,
    pub worktree: WorktreeId,
    /// Whether its branch went with it, as a parked copy's then does.
    pub delete_branch: bool,
    /// The hosts that hold a parked copy of it and weren't told yet.
    pub owed: Vec<DeviceId>,
}

impl Store {
    /// The worktrees removed here whose parked copies hosts still hold.
    pub fn removals(&self) -> &[Removal] {
        &self.removals.removals
    }

    /// Keeps `removal`, to be told to each host it's owed to.
    pub fn owe_removal(&mut self, removal: Removal) -> io::Result<()> {
        self.edit_removals(|file| file.removals.push(removal))
    }

    /// Notes that the removal of `worktree` is owed to none of `hosts` any more: told, or gone
    /// from the pool. A removal owed to no host is let go.
    pub fn owed_no_more(&mut self, worktree: &WorktreeId, hosts: &[DeviceId]) -> io::Result<()> {
        self.edit_removals(|file| {
            for removal in &mut file.removals {
                if removal.worktree == *worktree {
                    removal.owed.retain(|host| !hosts.contains(host));
                }
            }
            file.removals.retain(|removal| !removal.owed.is_empty());
        })
    }

    /// Changes the removals as `edit` does, written first.
    fn edit_removals(&mut self, edit: impl FnOnce(&mut RemovalsFile)) -> io::Result<()> {
        let mut removals = self.removals.clone();
        edit(&mut removals);
        kept::save(&self.dir.removals(), &removals)?;
        self.removals = removals;
        Ok(())
    }
}
