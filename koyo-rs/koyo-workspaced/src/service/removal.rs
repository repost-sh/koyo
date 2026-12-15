//! Removing a worktree (`InspectWorktree`, `RemoveWorktree`), named by its id: git says what
//! removing it would lose and the host's terminal daemon what runs in it; removing is held to
//! what the caller was shown, which git is asked again just before, stops what runs in it, and
//! has git remove it, and its branch when asked, and Koyo's record of it, with its id, goes with
//! its git folder. Followers hear the list after, whatever git said. Its parked copies on the
//! pool's other hosts go too (`crate::moves`). A worktree in a container on a server is removed
//! with its container (`cloud::worktrees::removal`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_git::Repo;
use koyo_workspace_control::{Code, Failure, Inspected, Loss, Removed, Worktree, WorktreeId};

use super::Service;
use crate::moves::parked_hosts;
use crate::wire;

impl Service {
    /// What removing the worktree `worktree` of `project` would lose, and what runs in it.
    pub(crate) fn inspect(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Inspected, Failure> {
        let (repo, path) = match self.linked_worktree(project, worktree) {
            Err(failure) if failure.code == Code::NotFound => {
                let which = self.in_container(project, worktree)?.ok_or(failure)?;
                return self.inspect_in_container(project, worktree, &which);
            }
            found => found?,
        };
        let loss = repo.inspect_removal(&path).map_err(wire::git)?;
        Ok(Inspected {
            loss: wire::loss(loss),
            terminals: self.terminals.running_in(&path)?,
        })
    }

    /// Stops what runs in the worktree `worktree` of `project` and removes it, and its branch
    /// when `delete_branch`, unless that would lose more than `shown`: then nothing is stopped.
    /// A branch that couldn't go with its worktree is said in the answer, the worktree gone. Once
    /// it's gone, the hosts its record said hold a parked copy are owed the removal of theirs.
    /// Refused with [`Code::Moving`] while a move of it waits or is under way.
    pub(crate) fn remove(
        self: &Arc<Self>,
        project: &Path,
        worktree: &WorktreeId,
        shown: Loss,
        delete_branch: bool,
    ) -> Result<Removed, Failure> {
        let (repo, path) = match self.linked_worktree(project, worktree) {
            Err(failure) if failure.code == Code::NotFound => {
                let which = self.in_container(project, worktree)?.ok_or(failure)?;
                return self.remove_in_container(project, worktree, which, (shown, delete_branch));
            }
            found => found?,
        };
        self.not_moving(worktree)?;
        let parked = parked_hosts(self, &path)?;
        let shown = wire::shown(shown);
        let now = repo.inspect_removal(&path).map_err(wire::git)?;
        if now.exceeds(&shown) {
            return Err(Failure::new(
                Code::Refused,
                "The worktree changed since you were asked. Look again before deleting it.",
            ));
        }
        self.end_editor(worktree);
        self.terminals.stop_in(&path)?;
        let removed = repo.remove_worktree(&path, &shown, delete_branch);
        self.follows.changed(project);
        let key = self.store.lock().key(project).cloned();
        let gone = !koyo_git::exists(&self.places.of(&path), &path).map_err(wire::git)?;
        if gone && let Some(key) = key {
            self.owe_removal((key, worktree.clone()), delete_branch, parked);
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
    /// `worktree`, as git lists it now: the main checkout can't be removed.
    fn linked_worktree(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(Repo, PathBuf), Failure> {
        let (repo, listed) = self.listed_worktree(project, worktree)?;
        if listed.main {
            return Err(Failure::new(
                Code::Invalid,
                format!(
                    "{} is the project's main checkout, which git can't remove.",
                    listed.path.display()
                ),
            ));
        }
        Ok((repo, listed.path))
    }

    /// The repository of `project`, one of the host's, and its checkout `worktree` as the host
    /// lists it now: an id that isn't one of this project's listed checkouts' is none of its.
    pub(crate) fn listed_worktree(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(Repo, Worktree), Failure> {
        self.listed(project)?;
        let (repo, worktrees) = self.open_listing(project)?;
        let listed = self.identify(worktrees)?;
        match listed.into_iter().find(|listed| listed.id == *worktree) {
            Some(listed) => Ok((repo, listed)),
            None => Err(Failure::new(
                Code::NotFound,
                format!("{} has no worktree {worktree}.", project.display()),
            )),
        }
    }
}
