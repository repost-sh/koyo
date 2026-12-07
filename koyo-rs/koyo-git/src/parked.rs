//! The copy a worktree leaves on a host it moves away from, parked (`docs/hosts.md` H4, 4.5): the
//! snapshot sent from it is kept under refs of the copy until the work comes back or the copy is
//! removed. When the work comes back, the copy must hold exactly that snapshot. Then its tracked
//! and untracked files become the snapshot that arrives, its branch that snapshot's tip and its
//! index what was staged there, and its ignored files, its dependencies and build caches, stay.

use std::path::Path;

use crate::command::{Git, GitError, Result};
use crate::snapshot::{forget, held, keep, kept, under_way};
use crate::{Ref, Repo, Snapshot};

impl Repo {
    /// Keeps `sent`, the snapshot sent from the copy `copy` that stays here parked, under that
    /// copy's refs until [`Repo::unpark`].
    pub fn park(&self, copy: &str, sent: &Snapshot) -> Result<()> {
        keep(&self.path, &parked_refs(copy), sent)
    }

    /// Lets go of what [`Repo::park`] kept for the copy `copy`: once the work it was kept for
    /// has come back to it and turned over, or the copy is removed.
    pub fn unpark(&self, copy: &str) -> Result<()> {
        forget(&self.path, &parked_refs(copy))
    }

    /// Brings the copy `copy`, parked at `folder` on `branch`, forward to `arriving`, fetched
    /// here. This host is `here`, by the name the person knows it by. Refused, changing nothing,
    /// when the copy doesn't hold exactly what was sent from it.
    pub fn bring_forward(
        &self,
        folder: &Path,
        copy: &str,
        branch: &str,
        arriving: &Snapshot,
        here: &str,
    ) -> Result<()> {
        let parked = kept(&self.path, &parked_refs(copy))?;
        if !holds(folder, branch, &parked)? {
            return Err(GitError::refused(format!(
                "{here}'s copy of {branch} changed after the work left it."
            )));
        }
        switch(folder, branch, &parked, arriving)
    }

    /// Puts the copy `copy` at `folder`, brought forward to `arriving`, back to what it held
    /// when it was parked.
    pub fn put_back(
        &self,
        folder: &Path,
        copy: &str,
        branch: &str,
        arriving: &Snapshot,
    ) -> Result<()> {
        let parked = kept(&self.path, &parked_refs(copy))?;
        switch(folder, branch, arriving, &parked)
    }

    /// Discards what changed in the copy `copy` at `folder` since it was parked, so it holds
    /// exactly what was sent from it again: an operation under way is left, `branch` is checked
    /// out at the tip that left, and the tracked and untracked files and the index are those
    /// that left. Ignored files stay.
    pub fn discard_parked_changes(&self, folder: &Path, copy: &str, branch: &str) -> Result<()> {
        let parked = kept(&self.path, &parked_refs(copy))?;
        let git = || Git::without_hooks(folder);
        if let Some(operation) = under_way(folder)? {
            git().args([operation, "--quit"]).run()?;
        }
        let full = Ref::Local(branch.to_owned()).full();
        git().args(["update-ref", &full, &parked.tip]).run()?;
        git().args(["symbolic-ref", "HEAD", &full]).run()?;
        git()
            .args(["read-tree", "--reset", "-u", &parked.work])
            .run()?;
        git().args(["clean", "--force", "-d", "--quiet"]).run()?;
        index(folder, parked.index())
    }
}

/// Where the parked copy `copy` keeps the snapshot sent from it.
fn parked_refs(copy: &str) -> String {
    format!("refs/koyo/parked/{copy}")
}

/// Whether the checkout at `folder` holds exactly `parked`: `branch` checked out at its tip,
/// nothing under way, and its index and working tree, ignored files left out, the snapshot's.
fn holds(folder: &Path, branch: &str, parked: &Snapshot) -> Result<bool> {
    let checked_out = Git::without_hooks(folder)
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .read_optional();
    if checked_out != Some(Ref::Local(branch.to_owned()).full()) || under_way(folder)?.is_some() {
        return Ok(false);
    }
    let held = held(folder)?;
    let trees = Git::without_hooks(folder)
        .arg("rev-parse")
        .arg(format!("{}^{{tree}}", parked.index()))
        .arg(format!("{}^{{tree}}", parked.work))
        .read()?;
    let mut trees = trees.lines();
    Ok(held.tip == parked.tip
        && trees.next() == Some(held.staged.as_str())
        && trees.next() == Some(held.work.as_str()))
}

/// Takes the checkout at `folder`, holding `from`, to `to`: its files, `branch` and its index.
/// Files `to` would put where an ignored one is stop it. A step that fails has those before it
/// undone, so the checkout holds `from` again.
fn switch(folder: &Path, branch: &str, from: &Snapshot, to: &Snapshot) -> Result<()> {
    let full = Ref::Local(branch.to_owned()).full();
    let set_branch = |tip: &str, was: &str| {
        Git::without_hooks(folder)
            .args(["update-ref", &full, tip, was])
            .run()
    };
    index(folder, &from.work)?;
    files(folder, &from.work, &to.work).inspect_err(|_| {
        index(folder, from.index()).ok();
    })?;
    set_branch(&to.tip, &from.tip).inspect_err(|_| {
        files(folder, &to.work, &from.work).ok();
        index(folder, from.index()).ok();
    })?;
    index(folder, to.index()).inspect_err(|_| {
        set_branch(&from.tip, &to.tip).ok();
        files(folder, &to.work, &from.work).ok();
        index(folder, from.index()).ok();
    })
}

/// Sets the index of the checkout at `folder` to `commit`'s files, whatever is on disk, keeping
/// what it knows of the files that stay the same and learning it of the rest.
fn index(folder: &Path, commit: &str) -> Result<()> {
    Git::without_hooks(folder)
        .args(["read-tree", "--reset", commit])
        .run()?;
    Git::without_hooks(folder)
        .args(["update-index", "-q", "--refresh"])
        .run()
}

/// Takes the files of the checkout at `folder`, and its index, from `from`'s to `to`'s, as a
/// checkout does: files only `from` has go, and a file only `to` has is refused where an
/// untracked or ignored one is.
fn files(folder: &Path, from: &str, to: &str) -> Result<()> {
    Git::without_hooks(folder)
        .args(["read-tree", "-m", "-u", from, to])
        .run()
}
