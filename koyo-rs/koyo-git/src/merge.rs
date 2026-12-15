//! A branch merged into another in a repository (`docs/cloud.md` 4.2 step 6), as a saved
//! environment's `koyo/environment` is merged into the project's default branch on this Mac: with
//! no program of the person's run (`hookless`); in the checkout that has the branch checked out,
//! when it has no changes, brought forward when it can be, else with a merge commit by whom the
//! merge says, once git finds it merges cleanly; with no checkout of it, moved only when that's
//! bringing it forward. Anything else is refused, nothing changed, in git's words where git has
//! them.

use crate::command::{GitError, Result};
use crate::hookless::Hookless;
use crate::{Ref, Repo, Signature};

/// How a branch went into another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merged {
    /// It was in it already.
    Already,
    /// The other was brought forward to it.
    Forward,
    /// A merge commit of the two was made, in the checkout that has the other checked out.
    Commit,
}

impl Repo {
    /// Merges the branch `branch` into the branch `into`, a merge commit by `by`.
    pub fn merge_branch(&self, branch: &str, into: &str, by: &Signature) -> Result<Merged> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        let tip = |name: &str| {
            let full = format!("{}^{{commit}}", Ref::Local(name.to_owned()).full());
            let found = (hookless.git(&self.path)?)
                .args(["rev-parse", "--verify", "--quiet", &full])
                .find()?;
            let found = found.map(|tip| tip.trim().to_owned());
            found.ok_or_else(|| GitError::refused(format!("{name} isn't a branch here")))
        };
        let (theirs, ours) = (tip(branch)?, tip(into)?);
        let follows = |later: &str, earlier: &str| {
            (hookless.git(&self.path)?)
                .args(["merge-base", "--is-ancestor", earlier, later])
                .succeeds()
        };
        if follows(&ours, &theirs)? {
            return Ok(Merged::Already);
        }
        let forward = follows(&theirs, &ours)?;
        let worktrees = self.worktrees()?;
        let checkout = worktrees.iter().find(|worktree| worktree.head.branch() == Some(into));
        let Some(checkout) = checkout else {
            if !forward {
                return Err(GitError::refused(format!(
                    "{into} has commits {branch} lacks, and no checkout here has {into} to merge \
                     them in"
                )));
            }
            let full = Ref::Local(into.to_owned()).full();
            (hookless.git(&self.path)?)
                .args(["update-ref", &full, &theirs, &ours])
                .run()?;
            return Ok(Merged::Forward);
        };
        let at = &checkout.path;
        let changes = (hookless.git(at)?)
            .args(["status", "--porcelain", "--untracked-files=no"])
            .read()?;
        if !changes.trim().is_empty() {
            return Err(GitError::refused(format!(
                "{} has changes not committed",
                at.display()
            )));
        }
        if forward {
            (hookless.git(at)?)
                .args(["merge", "--quiet", "--ff-only", &theirs])
                .run()?;
            return Ok(Merged::Forward);
        }
        let (clean, said) = (hookless.git(&self.path)?)
            .args(["merge-tree", "--write-tree", "--name-only", &ours, &theirs])
            .answered()?;
        if !clean {
            let conflict = said.lines().find(|line| line.starts_with("CONFLICT"));
            let conflict = conflict.unwrap_or("The two change the same lines");
            return Err(GitError::refused(conflict));
        }
        let message = format!("Merge branch '{branch}'");
        (by.on(hookless.git(at)?))
            .args(["merge", "--quiet", "--no-ff", "--no-edit", "-m", &message, branch])
            .run()?;
        Ok(Merged::Commit)
    }
}
