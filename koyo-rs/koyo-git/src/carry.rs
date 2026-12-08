//! The ignored files a worktree's first arrival on a host brings along (`docs/hosts.md` 4.4,
//! step 7 of 4.3): those the person kept ticked, committed at the source as one more commit of
//! the move, whose tree holds just them, so they travel in the same fetch as the snapshot; and
//! written out of that tree at the destination where they were, never over a file that is there.

use std::path::{Path, PathBuf};

use crate::Repo;
use crate::command::Result;
use crate::files;
use crate::hookless::Hookless;
use crate::snapshot::{OwnIndex, commit, move_refs};

/// Commits `files`, files git ignores in the worktree at `worktree` of the repository at
/// `repository`, by their paths there, as a tree that holds just them, and keeps the commit under
/// the refs of the move `id`, to be fetched with the move's snapshot ([`Repo::fetch_move`]) and
/// written out on its first arrival ([`Repo::write_carried`]). Nothing is kept when there are no
/// files.
pub(crate) fn carry(
    hookless: &Hookless,
    (repository, worktree): (&Path, &Path),
    id: &str,
    files: &[String],
) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let own = OwnIndex::empty(hookless, worktree, &index_of(hookless, worktree)?);
    own.git(hookless)
        .env("GIT_LITERAL_PATHSPECS", "1")
        .args(["add", "--force", "--"])
        .args(files)
        .run()?;
    let tree = own.git(hookless).arg("write-tree").read()?;
    let carried = commit(
        hookless,
        worktree,
        tree.trim(),
        None,
        "The ignored files that came along.",
    )?;
    hookless
        .git(repository)
        .args(["update-ref", &carried_ref(id), &carried, ""])
        .run()
}

impl Repo {
    /// Writes the files the move `id` carried ([`Repo::carry`]), fetched here, into the
    /// worktree at `folder`, each where it was in the worktree it came from, but none where a
    /// file or folder is already: those stay as they are. Nothing when the move carried none.
    pub fn write_carried(&self, folder: &Path, id: &str) -> Result<()> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        let tree = format!("{}^{{tree}}", carried_ref(id));
        let Some(tree) = hookless
            .git(&self.path)
            .args(["rev-parse", "--verify", "--quiet", &tree])
            .find()?
        else {
            return Ok(());
        };
        let tree = tree.trim();
        let listed = hookless
            .git(&self.path)
            .args(["ls-tree", "-r", "-z", "--name-only", tree])
            .read()?;
        let carried: Vec<&str> = crate::command::nul_fields(&listed)
            .filter(|path| !path.is_empty())
            .collect();
        let there = files::kinds(&self.place, folder, &carried)?;
        let free: Vec<&str> = (carried.into_iter().zip(there))
            .filter_map(|(path, there)| there.is_none().then_some(path))
            .collect();
        if free.is_empty() {
            return Ok(());
        }
        let own = OwnIndex::empty(&hookless, folder, &index_of(&hookless, folder)?);
        own.git(&hookless).args(["read-tree", tree]).run()?;
        own.git(&hookless)
            .args(["checkout-index", "--"])
            .args(free)
            .run()
    }
}

/// Where the move `id` keeps the commit of the ignored files it carries.
fn carried_ref(id: &str) -> String {
    format!("{}/files", move_refs(id))
}

/// The index file of the checkout at `worktree`, which an index of Koyo's own goes beside.
fn index_of(hookless: &Hookless, worktree: &Path) -> Result<PathBuf> {
    let index = hookless
        .git(worktree)
        .args(["rev-parse", "--path-format=absolute", "--git-path", "index"])
        .read()?;
    Ok(PathBuf::from(index.trim_end_matches('\n')))
}
