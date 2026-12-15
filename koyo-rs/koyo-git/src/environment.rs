//! A project's environment in its commits (`docs/cloud.md` 3.5): the folder `.koyo/` of a
//! commit, known by its tree's id, with `.koyo/koyo.yml`, which says how the project is installed
//! and started. A commit without that file has no environment; the project's empty environment,
//! git's empty tree, stands for it (4.2). A checkout's `.koyo/` as an agent writes it is read
//! here too, and saved (`save`).
//!
//! An environment is made from a new worktree's base, or from a move's work as it left its
//! source, `.koyo/` uncommitted there and all (3.6). Once made, an environment made from a move's
//! work keeps the move's tip in its place, and nothing of the work is left in it, so no worktree
//! copied from it carries another's uncommitted work.

mod save;

use std::path::Path;

use koyo_place::Place;
pub use save::EnvironmentCommit;

use crate::carry::index_of;
use crate::command::{Git, Result, nul_fields, spelled};
use crate::files;
use crate::hookless::Hookless;
use crate::pipe::base_ref;
use crate::snapshot::{OwnIndex, move_refs};
use crate::{Ref, Repo};

/// The folder that holds a project's environment, in its checkout.
const FOLDER: &str = ".koyo";
/// The file that says how the project is installed and started.
const FILE: &str = ".koyo/koyo.yml";
/// The ref an environment's own repository keeps the commit it was made from under.
const ENVIRONMENT: &str = "refs/koyo/environment";

/// The commit an environment is made from, as the server's repository keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept<'a> {
    /// The base of the fetch `id` of a new worktree, under the fetch's ref.
    Base(&'a str),
    /// The work of the move `id`, under the move's refs: its source's working tree as it left,
    /// committed on the branch's tip.
    Move(&'a str),
}

impl Kept<'_> {
    /// The ref the commit is kept under.
    fn reference(self) -> String {
        match self {
            Kept::Base(id) => base_ref(id),
            Kept::Move(id) => format!("{}/work", move_refs(id)),
        }
    }
}

/// Whether the checkout at `worktree`, in `place`, has an environment as it stands: a file
/// `.koyo/koyo.yml`, committed or not, looked at where the checkout is.
pub fn environment_in(place: &Place, worktree: &Path) -> Result<bool> {
    let kinds = files::kinds(place, worktree, &[FILE])?;
    Ok(kinds.first().is_some_and(|kind| kind.as_ref().is_some_and(|kind| kind.file)))
}

/// The files git tracks in the checkout at `worktree`, in `place`, at any depth, named one of
/// `names`, which names one at least: their paths in it, in git's order. A project's lockfiles
/// are found so (`docs/cloud.md` 4.2 step 4).
pub fn tracked_named(place: &Place, worktree: &Path, names: &[&str]) -> Result<Vec<String>> {
    tracked_of(place, worktree, names.iter().map(|name| format!(":(glob)**/{name}")))
}

/// Those of `paths`, which holds one at least, each a path in the checkout at `worktree`, in
/// `place`, that git tracks there, in git's order. A project's own compose file is found so
/// (`docs/cloud.md` 4.2 step 4).
pub fn tracked(place: &Place, worktree: &Path, paths: &[&str]) -> Result<Vec<String>> {
    tracked_of(place, worktree, paths.iter().map(|path| format!(":(literal){path}")))
}

/// The files git tracks in the checkout at `worktree`, in `place`, that the pathspecs `specs`
/// match: their paths in it, in git's order.
fn tracked_of(
    place: &Place,
    worktree: &Path,
    specs: impl Iterator<Item = String>,
) -> Result<Vec<String>> {
    let listed = (Git::at(place, worktree)?)
        .args(["ls-files", "-z", "--"])
        .args(specs)
        .read()?;
    Ok(nul_fields(&listed).filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

/// A commit's environment, as its repository holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Environment {
    /// The id of the tree of its `.koyo/`.
    pub tree: String,
    /// What its `.koyo/koyo.yml` holds.
    pub yml: Vec<u8>,
}

impl Repo {
    /// Git's empty tree, in this repository's hash: the environment of a commit without
    /// `.koyo/koyo.yml`, which the project's empty environment is known by.
    pub fn empty_tree(&self) -> Result<String> {
        let tree = (self.git()?)
            .args(["hash-object", "-t", "tree", "/dev/null"])
            .read()?;
        Ok(tree.trim().to_owned())
    }

    /// The id of the tree of `.koyo/` as it stands in the checkout `checkout`, the files git
    /// ignores left out, as [`Repo::commit_environment`] commits it: staged in an index of
    /// Koyo's own, so the person's stays as it was. None while it has no `.koyo/koyo.yml`.
    pub fn environment_written(&self, checkout: &Path) -> Result<Option<String>> {
        if !files::exists(&self.place, &checkout.join(FILE))? {
            return Ok(None);
        }
        let hookless = Hookless::read(&self.place, &self.path)?;
        let own = OwnIndex::empty(&hookless, checkout, &index_of(&hookless, checkout)?);
        (own.git(&hookless)?)
            .args(["add", "--all", "--", FOLDER])
            .run()?;
        let tree = (own.git(&hookless)?)
            .arg("write-tree")
            .arg(format!("--prefix={FOLDER}/"))
            .read()?;
        Ok(Some(tree.trim().to_owned()))
    }

    /// The environment of `commit`, any commit this repository has; none when it has no
    /// `.koyo/koyo.yml`.
    pub fn environment_at(&self, commit: &str) -> Result<Option<Environment>> {
        let yml = format!("{commit}:{FILE}");
        let Some(blob) = (self.git()?)
            .args(["rev-parse", "--verify", "--quiet", &yml])
            .find()?
        else {
            return Ok(None);
        };
        let tree = (self.git()?)
            .args(["rev-parse", "--verify", &format!("{commit}:{FOLDER}")])
            .read()?;
        let yml = (self.git()?)
            .args(["cat-file", "blob", blob.trim()])
            .read()?;
        Ok(Some(Environment {
            tree: tree.trim().to_owned(),
            yml: yml.into_bytes(),
        }))
    }

    /// Those of `branches` whose tip has an environment, in the same order: asked of git all
    /// at once.
    pub fn with_environment(&self, branches: &[Ref]) -> Result<Vec<Ref>> {
        if branches.is_empty() {
            return Ok(Vec::new());
        }
        let mut asked = String::new();
        for branch in branches {
            asked.push_str(&branch.full());
            asked.push(':');
            asked.push_str(FILE);
            asked.push('\n');
        }
        let mut answered = Vec::new();
        (self.git()?)
            .args(["cat-file", "--batch-check=%(objecttype)"])
            .serve(asked.as_bytes(), &mut answered)?;
        let answered = String::from_utf8_lossy(&answered);
        Ok((branches.iter().zip(answered.lines()))
            .filter(|(_, answer)| *answer == "blob")
            .map(|(branch, _)| branch.clone())
            .collect())
    }

    /// Fetches the commit `kept` names from the repository at `from`, where this one is, as the
    /// commit an environment is made from, kept so: what a project's environment's own
    /// repository holds, which every worktree's container copied from it starts with. Its tip.
    pub fn take_environment(&self, from: &Path, kept: Kept<'_>) -> Result<String> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        hookless
            .git(&self.path)?
            .args(["fetch", "--quiet", "--no-tags", "--no-write-fetch-head", "--no-auto-gc"])
            .arg(spelled(from))
            .arg(format!("+{}:{ENVIRONMENT}", kept.reference()))
            .run()?;
        let tip = (hookless.git(&self.path)?)
            .args(["rev-parse", "--verify", ENVIRONMENT])
            .read()?;
        Ok(tip.trim().to_owned())
    }

    /// Leaves in an environment's own repository, once the environment is made from the commit
    /// `kept` names, only what every worktree copied from it may carry: a base as it is; for a
    /// move's work, the move's tip, the work's parent, in its place, and every object only the
    /// work held pruned.
    pub fn settle_environment(&self, kept: Kept<'_>) -> Result<()> {
        match kept {
            Kept::Base(_) => Ok(()),
            Kept::Move(_) => {
                let hookless = Hookless::read(&self.place, &self.path)?;
                let tip = format!("{ENVIRONMENT}^");
                (hookless.git(&self.path)?)
                    .args(["update-ref", ENVIRONMENT, &tip])
                    .run()?;
                (hookless.git(&self.path)?)
                    .args(["gc", "--quiet", "--prune=now"])
                    .run()
            }
        }
    }

    /// Checks the commit an environment is made from out, detached, in the folder `folder`, a
    /// checkout that's only for the environment's making.
    pub fn check_out_environment(&self, folder: &Path) -> Result<()> {
        Hookless::read(&self.place, &self.path)?
            .git(&self.path)?
            .args(["worktree", "add", "--quiet", "--detach", "--"])
            .arg(folder)
            .arg(ENVIRONMENT)
            .run()
    }

    /// Removes the checkout at `folder`, made for an environment's making, with whatever it
    /// holds: the repository keeps the commit.
    pub fn remove_environment_checkout(&self, folder: &Path) -> Result<()> {
        Hookless::read(&self.place, &self.path)?
            .git(&self.path)?
            .args(["worktree", "remove", "--force", "--"])
            .arg(folder)
            .run()
    }
}
