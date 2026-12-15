//! A worktree's first arrival on a host (`docs/hosts.md` 4.3, step 6): its branch made, or
//! brought up to the tip that arrives, and a checkout of it made from the snapshot, so that
//! everything uncommitted shows as uncommitted again; and the repository with no checkout a host
//! gets when it has none for the project (3.3).

use std::path::{Path, PathBuf};

use koyo_place::Place;

use crate::command::Result;
use crate::hookless::Hookless;
use crate::refusal::{MoveError, Refusal};
use crate::remove::parse_count;
use crate::{Ref, Repo, Snapshot, files, real_path};

/// What an arrival did, for [`Repo::undo_arrival`] or [`Repo::put_back`] to take away again: the
/// checkout a first arrival made, or the parked copy one brought forward, and the branch it
/// took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    /// The checkout, as git spells its folder.
    pub path: PathBuf,
    /// The branch it has checked out.
    pub branch: String,
    /// The snapshot's tip, where the branch is now.
    pub tip: String,
    /// Where the branch was before; `None` when arriving made it.
    pub branch_was: Option<String>,
}

impl Repo {
    /// Makes a repository with no checkout in `folder`, in `place`, for worktrees in another
    /// folder, with `origin` as its remote when the repository it comes from has one, so that a
    /// push from this host works once it has the credentials.
    pub fn init_bare(place: &Place, folder: &Path, origin: Option<&str>) -> Result<Repo> {
        files::make_folders(place, folder)?;
        let hookless = Hookless::read(place, folder)?;
        hookless
            .git(folder)?
            .args(["init", "--quiet", "--bare"])
            .run()?;
        if let Some(url) = origin {
            hookless
                .git(folder)?
                .args(["remote", "add", "origin", url])
                .run()?;
        }
        Ok(Repo {
            place: place.clone(),
            path: real_path(place, folder),
        })
    }

    /// Makes the worktree at `folder` from `snapshot`, fetched here, on `branch` at its tip: the
    /// folder holds the snapshot's files and the index what was staged, so `git status` reads
    /// as it did where the work comes from. Refused, changing nothing, when the branch is here
    /// with commits the tip lacks, or checked out in another worktree.
    pub fn arrive(
        &self,
        snapshot: &Snapshot,
        branch: &str,
        folder: &Path,
    ) -> std::result::Result<Arrival, MoveError> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        let was = self.branch_free(&hookless, branch, &snapshot.tip)?;
        hookless
            .git(&self.path)?
            .args([
                "update-ref",
                &Ref::Local(branch.to_owned()).full(),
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
        match self.check_out(&hookless, snapshot, branch, folder) {
            Ok(path) => {
                arrival.path = path;
                Ok(arrival)
            }
            Err(error) => {
                self.undo(&hookless, &arrival).ok();
                Err(error.into())
            }
        }
    }

    /// Takes away what [`Repo::arrive`] made: the worktree, with everything in its folder, and
    /// the branch, or the branch's move when it was here before. What's taken away already, by
    /// an earlier try or because an arrival cut short never made it, is skipped: a worktree
    /// that's gone, a branch that's where it was.
    pub fn undo_arrival(&self, arrival: &Arrival) -> Result<()> {
        self.undo(&Hookless::read(&self.place, &self.path)?, arrival)
    }

    /// [`Repo::undo_arrival`], with `hookless`'s settings.
    fn undo(&self, hookless: &Hookless, arrival: &Arrival) -> Result<()> {
        if self.lists(&arrival.path)? {
            hookless
                .git(&self.path)?
                .args(["worktree", "remove", "--force", "--"])
                .arg(real_path(&self.place, &arrival.path))
                .run()?;
        }
        self.branch_back(hookless, arrival)
    }

    /// Where `branch` is here, before a worktree arrives on it at `tip`, fetched here; refused
    /// when the branch is here with commits `tip` lacks, or checked out in a worktree. Nothing
    /// changes.
    pub(crate) fn branch_free(
        &self,
        hookless: &Hookless,
        branch: &str,
        tip: &str,
    ) -> std::result::Result<Option<String>, MoveError> {
        let was = self.tip(&Ref::Local(branch.to_owned()))?;
        if let Some(was) = &was {
            let ahead = hookless
                .git(&self.path)?
                .args(["rev-list", "--count", &format!("{tip}..{was}")])
                .read()?;
            if parse_count(&ahead)? > 0 {
                return Err(MoveError::Refused(Refusal::BranchAhead));
            }
        }
        let open = self.worktrees()?;
        if open
            .iter()
            .any(|worktree| worktree.head.branch() == Some(branch))
        {
            return Err(MoveError::Refused(Refusal::BranchOpen));
        }
        Ok(was)
    }

    /// Puts the branch `arrival` took back where it was: removed when the arrival made it. A
    /// branch that's where it was already is left.
    pub(crate) fn branch_back(&self, hookless: &Hookless, arrival: &Arrival) -> Result<()> {
        let branch = Ref::Local(arrival.branch.clone());
        if self.tip(&branch)? == arrival.branch_was {
            return Ok(());
        }
        let full = branch.full();
        let put_back = hookless.git(&self.path)?.arg("update-ref");
        match &arrival.branch_was {
            Some(was) => put_back.args([&full, was, &arrival.tip]),
            None => put_back.args(["-d", &full, &arrival.tip]),
        }
        .run()
    }

    /// Makes the worktree at `folder` on `branch`, holding `snapshot`'s working tree with its
    /// staged files in the index, and returns where git says it is.
    fn check_out(
        &self,
        hookless: &Hookless,
        snapshot: &Snapshot,
        branch: &str,
        folder: &Path,
    ) -> Result<PathBuf> {
        hookless
            .git(&self.path)?
            .args(["worktree", "add", "--quiet", "--no-checkout", "--"])
            .arg(folder)
            .arg(branch)
            .run()?;
        hookless
            .git(folder)?
            .args(["read-tree", "--reset", "-u", &snapshot.work])
            .run()?;
        hookless
            .git(folder)?
            .args(["read-tree", "-m", snapshot.index()])
            .run()?;
        Ok(real_path(&self.place, folder))
    }
}
