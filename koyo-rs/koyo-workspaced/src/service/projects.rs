//! The host's list of projects and the folder its new worktrees go in, as a client changes them.

use std::path::{Path, PathBuf};

use koyo_workspace_control::{Failure, Projects};

use super::{Service, not_absolute, stored};
use crate::follow::Follower;

impl Service {
    /// Follows the host's projects for `follower`, and lists them as they are now, under the
    /// store's lock, which every change to them is made and sent under.
    pub(crate) fn follow_projects(&self, follower: Follower<Projects>) -> Projects {
        let store = self.store.lock();
        self.follows.follow_projects(&store, follower)
    }

    /// Takes `project` off the host's projects, if it's there, ending every follow of it; the
    /// projects' followers are sent the new list.
    pub(crate) fn remove_project(&self, project: &Path) -> Result<(), Failure> {
        let mut store = self.store.lock();
        if store.remove(project).map_err(|error| stored(&error))? {
            self.follows.tell_projects(&store);
        }
        drop(store);
        self.follows.end_project(project);
        Ok(())
    }

    /// Puts new worktrees in `dir`, which must be absolute, or, with none, in the host's default.
    pub(crate) fn set_worktrees_dir(&self, dir: Option<PathBuf>) -> Result<(), Failure> {
        if let Some(dir) = dir.as_deref().filter(|dir| !dir.is_absolute()) {
            return Err(not_absolute(dir));
        }
        self.store
            .lock()
            .set_worktrees_dir(dir)
            .map_err(|error| stored(&error))
    }
}
