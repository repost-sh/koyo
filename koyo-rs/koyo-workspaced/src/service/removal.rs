//! Removing a worktree (`worktrees.inspect`, `worktrees.remove`), named by its id: git says what
//! removing it would lose and the host's terminal daemon what runs in it; removing is held to
//! what the caller was shown, which git is asked again just before, stops what runs in it, and
//! has git remove it, and its branch when asked, and the checkout's id goes with it. Followers
//! hear the list after, whatever git said.

use std::path::{Path, PathBuf};

use koyo_git::Repo;
use koyo_workspace_control::{Code, Failure, Inspected, Loss, Removed, WorktreeId};

use super::{Service, stored};
use crate::wire;

impl Service {
    /// What removing the worktree `worktree` of `project` would lose, and what runs in it.
    pub(super) fn inspect(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Inspected, Failure> {
        let (repo, path) = self.linked_worktree(project, worktree)?;
        let loss = repo.inspect_removal(&path).map_err(wire::git)?;
        Ok(Inspected {
            loss: wire::loss(loss),
            terminals: self.terminals.running_in(&path)?,
        })
    }

    /// Stops what runs in the worktree `worktree` of `project` and removes it, and its branch
    /// when `delete_branch`, unless that would lose more than `shown`: then nothing is stopped.
    /// A branch that couldn't go with its worktree is said in the answer, the worktree gone.
    pub(super) fn remove(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        shown: Loss,
        delete_branch: bool,
    ) -> Result<Removed, Failure> {
        let (repo, path) = self.linked_worktree(project, worktree)?;
        let shown = wire::shown(shown);
        let now = repo.inspect_removal(&path).map_err(wire::git)?;
        if now.exceeds(&shown) {
            return Err(Failure::new(
                Code::Refused,
                "The worktree changed since you were asked. Look again before deleting it.",
            ));
        }
        self.terminals.stop_in(&path)?;
        let removed = repo.remove_worktree(&path, &shown, delete_branch);
        self.follows.changed(project);
        let gone = !path.exists();
        if gone {
            (self.store.lock().forget(project, worktree)).map_err(|error| stored(&error))?;
        }
        match removed {
            Ok(()) => Ok(Removed { branch_kept: None }),
            Err(error) if gone => Ok(Removed {
                branch_kept: Some(error.message),
            }),
            Err(error) => Err(wire::git(error)),
        }
    }

    /// The repository of `project`, one of the host's, and the folder of its linked worktree
    /// `worktree`, as git lists it now: the main checkout can't be removed, and an id that isn't
    /// one of this project's checkouts' is none of its to stop or remove.
    fn linked_worktree(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(Repo, PathBuf), Failure> {
        self.listed(project)?;
        let repo = Repo::open(project).map_err(wire::git)?;
        let listed = self.identified(project, &repo)?;
        match listed.into_iter().find(|listed| listed.id == *worktree) {
            Some(listed) if listed.main => Err(Failure::new(
                Code::Invalid,
                format!(
                    "{} is the project's main checkout, which git can't remove.",
                    listed.path.display()
                ),
            )),
            Some(listed) => Ok((repo, listed.path)),
            None => Err(Failure::new(
                Code::NotFound,
                format!("{} has no worktree {worktree}.", project.display()),
            )),
        }
    }
}
