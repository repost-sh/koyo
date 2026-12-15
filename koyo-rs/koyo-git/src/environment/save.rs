//! An environment's save in git (`docs/cloud.md` 4.2 step 5): the checkout's `.koyo/` committed
//! on the commit it has checked out, by whom the save says, through an index of Koyo's own, so
//! the person's index, working tree and `HEAD` stay as they were, and kept under a fetch's ref,
//! which the server's repository takes it from ([`Repo::take_base_through`]); once it's tried,
//! the branch it's saved on brought to it, and `.koyo/`'s entries of the checkout's index made
//! the commit's; and the branch taken into this Mac's repository from the base a fetch kept
//! here, as far as git allows.

use std::path::Path;

use super::FOLDER;
use crate::carry::index_of;
use crate::command::{GitError, Result};
use crate::hookless::Hookless;
use crate::pipe::base_ref;
use crate::snapshot::OwnIndex;
use crate::{Ref, Repo, Signature};

/// A checkout's `.koyo/` committed for its save ([`Repo::commit_environment`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentCommit {
    /// The commit.
    pub commit: String,
    /// The commit the checkout had checked out, which it was committed on: what its branch is to
    /// be still when it's saved there.
    pub on: String,
}

impl Repo {
    /// Commits `.koyo/` as it stands in the checkout `checkout`, the files git ignores left out,
    /// on the commit it has checked out, saying `message`, by `by`, whoever the repository says
    /// commits: that commit itself when its `.koyo/` is already so. The commit is on no branch,
    /// and kept under the ref of the fetch `id` until [`Repo::forget_base`].
    pub fn commit_environment(
        &self,
        checkout: &Path,
        message: &str,
        id: &str,
        by: &Signature,
    ) -> Result<EnvironmentCommit> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        let head = (hookless.git(checkout)?)
            .args(["rev-parse", "HEAD^{commit}", "HEAD^{tree}"])
            .read()?;
        let (Some(tip), Some(tip_tree)) = (head.lines().next(), head.lines().nth(1)) else {
            return Err(GitError::refused(format!(
                "Git didn't say what {} has checked out.",
                checkout.display()
            )));
        };
        let own = OwnIndex::empty(&hookless, checkout, &index_of(&hookless, checkout)?);
        own.git(&hookless)?.args(["read-tree", tip]).run()?;
        (own.git(&hookless)?)
            .args(["add", "--all", "--", FOLDER])
            .run()?;
        let tree = own.git(&hookless)?.arg("write-tree").read()?;
        let tree = tree.trim();
        let commit = if tree == tip_tree {
            tip.to_owned()
        } else {
            let made = (by.on(hookless.git(checkout)?))
                .args(["commit-tree", tree, "-p", tip, "-m", message])
                .read()?;
            made.trim().to_owned()
        };
        (hookless.git(&self.path)?)
            .args(["update-ref", &base_ref(id), &commit])
            .run()?;
        Ok(EnvironmentCommit {
            commit,
            on: tip.to_owned(),
        })
    }

    /// Saves `saved`, committed in the checkout `checkout`, on its branch `branch`: the branch
    /// brought to it from the commit it was committed on, and refused in git's words when it
    /// isn't there any more; then `.koyo/`'s entries of the checkout's index made the commit's,
    /// so `git status` reads as it did. Nothing else of the person's index or working tree
    /// changes.
    pub fn save_environment(
        &self,
        checkout: &Path,
        branch: &str,
        saved: &EnvironmentCommit,
    ) -> Result<()> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        let full = Ref::Local(branch.to_owned()).full();
        (hookless.git(checkout)?)
            .args(["update-ref", &full, &saved.commit, &saved.on])
            .run()?;
        (hookless.git(checkout)?)
            .args(["reset", "--quiet", &saved.commit, "--", FOLDER])
            .run()
    }

    /// Takes the branch `branch` here from the base the fetch `id` kept
    /// ([`Repo::fetch_base_through`]): made when it isn't here, brought forward when the base
    /// comes after its tip, and else refused in git's words, as it is when a checkout here has
    /// it checked out. The fetch isn't quiet, as git says why it refused a branch only then. The
    /// base stays kept until [`Repo::forget_base`].
    pub fn take_branch(&self, id: &str, branch: &str) -> Result<()> {
        let taken = Ref::Local(branch.to_owned()).full();
        Hookless::read(&self.place, &self.path)?
            .git(&self.path)?
            .args(["fetch", "--no-tags", "--no-write-fetch-head", "--no-auto-gc", "."])
            .arg(format!("{}:{taken}", base_ref(id)))
            .run()
    }
}
