//! Removing a worktree (`worktrees.inspect`, `worktrees.remove`): git says what removing it
//! would lose and the host's terminal daemon what runs in it; removing is held to what the
//! caller was shown, which git is asked again just before, stops what runs in it, and has git
//! remove it, and its branch when asked. Followers hear the list after, whatever git said.

use std::path::Path;

use koyo_git::Repo;
use koyo_workspace_control::{Code, Failure, Inspected, Loss, Removed};

use super::{Service, not_absolute};
use crate::wire;

impl Service {
    /// What removing the worktree at `path` of `project` would lose, and what runs in it.
    pub(super) fn inspect(&self, project: &Path, path: &Path) -> Result<Inspected, Failure> {
        let repo = self.linked_worktree(project, path)?;
        let loss = repo.inspect_removal(path).map_err(wire::git)?;
        Ok(Inspected {
            loss: wire::loss(loss),
            terminals: self.terminals.running_in(path)?,
        })
    }

    /// Stops what runs in the worktree at `path` of `project` and removes it, and its branch
    /// when `delete_branch`, unless that would lose more than `shown`: then nothing is stopped.
    /// A branch that couldn't go with its worktree is said in the answer, the worktree gone.
    pub(super) fn remove(
        &self,
        project: &Path,
        path: &Path,
        shown: Loss,
        delete_branch: bool,
    ) -> Result<Removed, Failure> {
        let repo = self.linked_worktree(project, path)?;
        let shown = wire::shown(shown);
        let now = repo.inspect_removal(path).map_err(wire::git)?;
        if now.exceeds(&shown) {
            return Err(Failure::new(
                Code::Refused,
                "The worktree changed since you were asked. Look again before deleting it.",
            ));
        }
        self.terminals.stop_in(path)?;
        let removed = repo.remove_worktree(path, &shown, delete_branch);
        self.follows.changed(project);
        match removed {
            Ok(()) => Ok(Removed { branch_kept: None }),
            Err(error) if !path.exists() => Ok(Removed {
                branch_kept: Some(error.message),
            }),
            Err(error) => Err(wire::git(error)),
        }
    }

    /// The repository of `project`, one of the host's, of which `path` is a linked worktree as
    /// git lists it: the main checkout can't be removed, and a folder of another repository is
    /// none of this one's to stop or remove.
    fn linked_worktree(&self, project: &Path, path: &Path) -> Result<Repo, Failure> {
        if !path.is_absolute() {
            return Err(not_absolute(path));
        }
        self.listed(project)?;
        let repo = Repo::open(project).map_err(wire::git)?;
        let worktrees = repo.worktrees().map_err(wire::git)?;
        match worktrees.iter().find(|worktree| worktree.path == path) {
            Some(worktree) if worktree.is_main => Err(Failure::new(
                Code::Invalid,
                format!(
                    "{} is the project's main checkout, which git can't remove.",
                    path.display()
                ),
            )),
            Some(_) => Ok(repo),
            None => Err(Failure::new(
                Code::NotFound,
                format!(
                    "{} isn't a worktree of {}.",
                    path.display(),
                    project.display()
                ),
            )),
        }
    }
}
