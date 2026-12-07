//! The copy a worktree leaves on a host it moves away from, parked (`docs/hosts.md` H4, 4.5): the
//! snapshot sent from it is kept under refs of the copy until the work comes back or the copy is
//! removed. When the work comes back, the copy must hold exactly that snapshot. Then its tracked
//! and untracked files become the snapshot that arrives, its branch that snapshot's tip and its
//! index what was staged there, and its ignored files, its dependencies and build caches, stay.

use std::path::Path;

use crate::command::Result;
use crate::hookless::Hookless;
use crate::refusal::{MoveError, Refusal};
use crate::remove::worktree_head;
use crate::snapshot::{State, forget, held, keep, kept, under_way};
use crate::{Head, Ref, Repo, Snapshot};

impl Repo {
    /// Keeps `sent`, the snapshot sent from the copy `copy` that stays here parked, under that
    /// copy's refs until [`Repo::unpark`].
    pub fn park(&self, copy: &str, sent: &Snapshot) -> Result<()> {
        keep(
            &Hookless::read(&self.path)?,
            &self.path,
            &parked_refs(copy),
            sent,
        )
    }

    /// Lets go of what [`Repo::park`] kept for the copy `copy`: once the work it was kept for
    /// has come back to it and turned over, or the copy is removed.
    pub fn unpark(&self, copy: &str) -> Result<()> {
        forget(&Hookless::read(&self.path)?, &self.path, &parked_refs(copy))
    }

    /// Brings the copy `copy`, parked at `folder` on `branch`, forward to `arriving`, fetched
    /// here. Refused, changing nothing, when the copy doesn't hold exactly what was sent from it.
    pub fn bring_forward(
        &self,
        folder: &Path,
        copy: &str,
        branch: &str,
        arriving: &Snapshot,
    ) -> std::result::Result<(), MoveError> {
        let hookless = Hookless::read(&self.path)?;
        let parked = self.parked(&hookless, copy)?;
        if !holds(&hookless, folder, branch, &parked)? {
            return Err(MoveError::Refused(Refusal::ParkedChanged));
        }
        Ok(switch(&hookless, folder, branch, &parked, arriving)?)
    }

    /// Puts the copy `copy` at `folder`, brought forward to `arriving`, back to what it held
    /// when it was parked.
    pub fn put_back(
        &self,
        folder: &Path,
        copy: &str,
        branch: &str,
        arriving: &Snapshot,
    ) -> std::result::Result<(), MoveError> {
        let hookless = Hookless::read(&self.path)?;
        let parked = self.parked(&hookless, copy)?;
        Ok(switch(&hookless, folder, branch, arriving, &parked)?)
    }

    /// Discards what changed in the copy `copy` at `folder` since it was parked, so it holds
    /// exactly what was sent from it again: an operation under way is left, `branch` is checked
    /// out at the tip that left, and the tracked and untracked files and the index are those
    /// that left. Ignored files stay.
    pub fn discard_parked_changes(
        &self,
        folder: &Path,
        copy: &str,
        branch: &str,
    ) -> std::result::Result<(), MoveError> {
        let hookless = Hookless::read(&self.path)?;
        let parked = self.parked(&hookless, copy)?;
        let git = || hookless.git(folder);
        if let Some(operation) = under_way(&hookless, folder)? {
            git().args([operation.command(), "--quit"]).run()?;
        }
        let full = Ref::Local(branch.to_owned()).full();
        git().args(["update-ref", &full, &parked.tip]).run()?;
        git().args(["symbolic-ref", "HEAD", &full]).run()?;
        git()
            .args(["read-tree", "--reset", "-u", &parked.work])
            .run()?;
        git().args(["clean", "--force", "-d", "--quiet"]).run()?;
        Ok(index(&hookless, folder, parked.index())?)
    }

    /// The snapshot kept for the parked copy `copy`. Refused when none is.
    fn parked(&self, hookless: &Hookless, copy: &str) -> std::result::Result<Snapshot, MoveError> {
        kept(hookless, &self.path, &parked_refs(copy))?
            .ok_or(MoveError::Refused(Refusal::NotParked))
    }
}

/// Where the parked copy `copy` keeps the snapshot sent from it.
fn parked_refs(copy: &str) -> String {
    format!("refs/koyo/parked/{copy}")
}

/// Whether the checkout at `folder` holds exactly `parked`: `branch` checked out at its tip,
/// nothing under way, and its index and working tree, ignored files left out, the snapshot's.
fn holds(hookless: &Hookless, folder: &Path, branch: &str, parked: &Snapshot) -> Result<bool> {
    let (checked_out, _) = worktree_head(folder)?;
    if checked_out != Head::Branch(branch.to_owned()) {
        return Ok(false);
    }
    let state = State::read(hookless, folder)?;
    if state.under_way.is_some() {
        return Ok(false);
    }
    let held = held(hookless, folder, &state)?;
    let trees = hookless
        .git(folder)
        .arg("rev-parse")
        .arg(format!("{}^{{tree}}", parked.index()))
        .arg(format!("{}^{{tree}}", parked.work))
        .read()?;
    let mut trees = trees.lines();
    Ok(state.tip == parked.tip
        && trees.next() == Some(held.staged.as_str())
        && trees.next() == Some(held.work.as_str()))
}

/// Takes the checkout at `folder`, holding `from`, to `to`: its files, `branch` and its index.
/// Files `to` would put where an ignored one is stop it. A step that fails has those before it
/// undone, the last first, so the checkout holds `from` again.
fn switch(
    hookless: &Hookless,
    folder: &Path,
    branch: &str,
    from: &Snapshot,
    to: &Snapshot,
) -> Result<()> {
    let full = Ref::Local(branch.to_owned()).full();
    let set_branch = |tip: &str, was: &str| {
        hookless
            .git(folder)
            .args(["update-ref", &full, tip, was])
            .run()
    };
    let mut taken = Taken::default();
    taken.then(index(hookless, folder, &from.work), || {
        index(hookless, folder, from.index())
    })?;
    taken.then(files(hookless, folder, &from.work, &to.work), || {
        files(hookless, folder, &to.work, &from.work)
    })?;
    taken.then(set_branch(&to.tip, &from.tip), || {
        set_branch(&from.tip, &to.tip)
    })?;
    taken.last(index(hookless, folder, to.index()))
}

/// The steps of a [`switch`] taken so far, each with what undoes it.
#[derive(Default)]
struct Taken<'a> {
    undos: Vec<Box<dyn Fn() -> Result<()> + 'a>>,
}

impl<'a> Taken<'a> {
    /// A step just taken, which gave `done`, and what undoes it if a later one fails. When it
    /// failed, the steps taken before it are undone instead.
    fn then(&mut self, done: Result<()>, undo: impl Fn() -> Result<()> + 'a) -> Result<()> {
        done.inspect_err(|_| self.undo())?;
        self.undos.push(Box::new(undo));
        Ok(())
    }

    /// The last step, which gave `done`. When it failed, the steps taken before it are undone.
    fn last(self, done: Result<()>) -> Result<()> {
        done.inspect_err(|_| self.undo())
    }

    /// Undoes the steps taken, the last first.
    fn undo(&self) {
        for undo in self.undos.iter().rev() {
            undo().ok();
        }
    }
}

/// Sets the index of the checkout at `folder` to `commit`'s files, whatever is on disk, keeping
/// what it knows of the files that stay the same and learning it of the rest.
fn index(hookless: &Hookless, folder: &Path, commit: &str) -> Result<()> {
    hookless
        .git(folder)
        .args(["read-tree", "--reset", commit])
        .run()?;
    hookless
        .git(folder)
        .args(["update-index", "-q", "--refresh"])
        .run()
}

/// Takes the files of the checkout at `folder`, and its index, from `from`'s to `to`'s, as a
/// checkout does: files only `from` has go, and a file only `to` has is refused where an
/// untracked or ignored one is.
fn files(hookless: &Hookless, folder: &Path, from: &str, to: &str) -> Result<()> {
    hookless
        .git(folder)
        .args(["read-tree", "-m", "-u", from, to])
        .run()
}
