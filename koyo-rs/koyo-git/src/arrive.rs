//! A worktree's first arrival on a host (`docs/hosts.md` 4.3, step 6): its branch made, or
//! brought up to the tip that arrives, and a checkout of it made from the snapshot, so that
//! everything uncommitted shows as uncommitted again; and the repository with no checkout a host
//! gets when it has none for the project (3.3).

use std::path::{Path, PathBuf};

use crate::command::{Git, GitError, Result};
use crate::remove::parse_count;
use crate::{Ref, Repo, Snapshot, real_path};

/// What a first arrival made, for [`Repo::undo_arrival`] to take away again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    /// The checkout made, as git spells its folder.
    pub path: PathBuf,
    /// The branch it has checked out.
    pub branch: String,
    /// The snapshot's tip, where the branch is now.
    pub tip: String,
    /// Where the branch was before; `None` when arriving made it.
    pub branch_was: Option<String>,
}

impl Repo {
    /// Makes a repository with no checkout in `folder`, for worktrees in another folder, with
    /// `origin` as its remote when the repository it comes from has one, so that a push from
    /// this host works once it has the credentials.
    pub fn init_bare(folder: &Path, origin: Option<&str>) -> Result<Repo> {
        std::fs::create_dir_all(folder).map_err(|error| {
            GitError::refused(format!("Could not create {}: {error}", folder.display()))
        })?;
        Git::without_hooks(folder)
            .args(["init", "--quiet", "--bare"])
            .run()?;
        if let Some(url) = origin {
            Git::without_hooks(folder)
                .args(["remote", "add", "origin", url])
                .run()?;
        }
        Ok(Repo {
            path: real_path(folder),
        })
    }

    /// Makes the worktree at `folder` from `snapshot`, fetched here, on `branch` at its tip: the
    /// folder holds the snapshot's files and the index what was staged, so `git status` reads
    /// as it did where the work comes from. This host is `here` and that one `source`, by the
    /// names the person knows them by. Refused, changing nothing, when the branch is here with
    /// commits the tip lacks, or checked out in another worktree.
    pub fn arrive(
        &self,
        snapshot: &Snapshot,
        branch: &str,
        folder: &Path,
        here: &str,
        source: &str,
    ) -> Result<Arrival> {
        let full = Ref::Local(branch.to_owned()).full();
        let was = Git::without_hooks(&self.path)
            .args(["rev-parse", "--verify", "--quiet", &full])
            .read_optional();
        if let Some(was) = &was {
            let ahead = Git::without_hooks(&self.path)
                .args(["rev-list", "--count", &format!("{}..{was}", snapshot.tip)])
                .read()?;
            if parse_count(&ahead)? > 0 {
                return Err(GitError::refused(format!(
                    "{here} has commits on {branch} that {source} doesn't."
                )));
            }
        }
        let open = self.worktrees()?;
        if open
            .iter()
            .any(|worktree| worktree.head.branch() == Some(branch))
        {
            return Err(GitError::refused(format!(
                "{here} has {branch} open in another worktree."
            )));
        }
        Git::without_hooks(&self.path)
            .args([
                "update-ref",
                &full,
                &snapshot.tip,
                was.as_deref().unwrap_or(""),
            ])
            .run()?;
        let mut arrival = Arrival {
            path: folder.to_owned(),
            branch: branch.to_owned(),
            tip: snapshot.tip.clone(),
            branch_was: was,
        };
        match self.check_out(snapshot, branch, folder) {
            Ok(path) => {
                arrival.path = path;
                Ok(arrival)
            }
            Err(error) => {
                self.undo_arrival(&arrival).ok();
                Err(error)
            }
        }
    }

    /// Takes away what [`Repo::arrive`] made: the worktree, with everything in its folder, and
    /// the branch, or the branch's move when it was here before. A worktree already gone, from
    /// an earlier try that couldn't put the branch back, is skipped.
    pub fn undo_arrival(&self, arrival: &Arrival) -> Result<()> {
        let made = real_path(&arrival.path);
        let listed = self.worktrees()?;
        if listed
            .iter()
            .any(|worktree| real_path(&worktree.path) == made)
        {
            Git::without_hooks(&self.path)
                .args(["worktree", "remove", "--force", "--"])
                .arg(&made)
                .run()?;
        }
        let full = Ref::Local(arrival.branch.clone()).full();
        let put_back = Git::without_hooks(&self.path).arg("update-ref");
        match &arrival.branch_was {
            Some(was) => put_back.args([&full, was, &arrival.tip]),
            None => put_back.args(["-d", &full, &arrival.tip]),
        }
        .run()
    }

    /// Makes the worktree at `folder` on `branch`, holding `snapshot`'s working tree with its
    /// staged files in the index, and returns where git says it is.
    fn check_out(&self, snapshot: &Snapshot, branch: &str, folder: &Path) -> Result<PathBuf> {
        Git::without_hooks(&self.path)
            .args(["worktree", "add", "--quiet", "--no-checkout", "--"])
            .arg(folder)
            .arg(branch)
            .run()?;
        Git::without_hooks(folder)
            .args(["read-tree", "--reset", "-u", &snapshot.work])
            .run()?;
        Git::without_hooks(folder)
            .args(["read-tree", "-m", snapshot.index()])
            .run()?;
        Ok(real_path(folder))
    }
}
