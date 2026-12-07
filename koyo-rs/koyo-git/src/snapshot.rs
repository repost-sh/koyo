//! A worktree's work as commits (`docs/hosts.md` 4.3, step 4): its working tree as it is,
//! ignored files left out, and what is staged, each committed on top of its branch's tip through
//! an index of Koyo's own, so the person's index and their `git status` stay as they were. The
//! commits are kept under refs of the move that takes them to another host, or of the copy a
//! worktree leaves parked on one, which a ref of their own holds for as long as they're needed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::Repo;
use crate::command::{Git, GitError, Result, nul_fields};

/// The name and address a snapshot is committed under, since a host may have no identity of the
/// person's set up.
const IDENTITY: (&str, &str) = ("Koyo", "moves@koyo.codes");

/// A worktree's work as it was when it left a host: its branch's tip, and what was staged and
/// what was in its working tree, ignored files left out, as commits on that tip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// The commit the worktree had checked out: its branch's tip.
    pub tip: String,
    /// What was staged, as a commit on `tip`; `None` when that was `tip` itself.
    pub staged: Option<String>,
    /// The working tree, ignored files left out, as a commit on `tip`.
    pub work: String,
}

impl Snapshot {
    /// The commit whose files were staged: `staged`, or `tip` when nothing was.
    pub fn index(&self) -> &str {
        self.staged.as_deref().unwrap_or(&self.tip)
    }
}

impl Repo {
    /// Snapshots the worktree at `worktree`, which the person knows as `name`, and keeps the
    /// commits under the refs of the move `id` until [`Repo::forget_move`]. Refused, changing
    /// nothing, while a merge, rebase, cherry-pick or revert is under way, or when the worktree
    /// has submodules or Git LFS files.
    pub fn snapshot(&self, worktree: &Path, name: &str, id: &str) -> Result<Snapshot> {
        if let Some(operation) = under_way(worktree)? {
            return Err(GitError::refused(format!(
                "Finish the {operation} in {name} first."
            )));
        }
        if has_lfs_files(worktree)? {
            return Err(GitError::refused(
                "Koyo can't move a worktree with Git LFS files yet.",
            ));
        }
        let held = held(worktree)?;
        if has_submodules(worktree, &held.staged)? || has_submodules(worktree, &held.work)? {
            return Err(GitError::refused(
                "Koyo can't move a worktree with submodules yet.",
            ));
        }
        let tip_tree = Git::without_hooks(worktree)
            .args(["rev-parse", &format!("{}^{{tree}}", held.tip)])
            .read()?;
        let work = commit(
            worktree,
            &held.work,
            &held.tip,
            "The working tree, as it moved.",
        )?;
        let staged = (held.staged != tip_tree.trim())
            .then(|| {
                commit(
                    worktree,
                    &held.staged,
                    &held.tip,
                    "What was staged, as it moved.",
                )
            })
            .transpose()?;
        let snapshot = Snapshot {
            tip: held.tip,
            staged,
            work,
        };
        keep(&self.path, &move_refs(id), &snapshot)?;
        Ok(snapshot)
    }

    /// Removes the refs the move `id` kept its commits under here: once the move has turned
    /// over, or to undo [`Repo::snapshot`] or [`Repo::fetch_move`].
    pub fn forget_move(&self, id: &str) -> Result<()> {
        forget(&self.path, &move_refs(id))
    }
}

/// Where the move `id` keeps its commits, on both hosts.
pub(crate) fn move_refs(id: &str) -> String {
    format!("refs/koyo/moves/{id}")
}

/// What a checkout holds: the commit it has checked out, the tree its index stages, and its
/// working tree's, ignored files left out.
pub(crate) struct Held {
    pub tip: String,
    pub staged: String,
    pub work: String,
}

/// Reads what the checkout at `worktree` holds. Its files are written into the repository as
/// objects, through an index of Koyo's own, and nothing the person sees changes.
pub(crate) fn held(worktree: &Path) -> Result<Held> {
    let tip = Git::without_hooks(worktree)
        .args(["rev-parse", "--verify", "HEAD^{commit}"])
        .read()?;
    let index = OwnIndex::copied(worktree)?;
    let staged = index.git().arg("write-tree").read()?;
    index.git().args(["add", "--all"]).run()?;
    let work = index.git().arg("write-tree").read()?;
    Ok(Held {
        tip: tip.trim().to_owned(),
        staged: staged.trim().to_owned(),
        work: work.trim().to_owned(),
    })
}

/// The operation under way in the checkout at `worktree`, by the git command that runs it:
/// `merge`, `rebase`, `cherry-pick` or `revert`.
pub(crate) fn under_way(worktree: &Path) -> Result<Option<&'static str>> {
    const STATES: [(&str, &str); 5] = [
        ("MERGE_HEAD", "merge"),
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
    ];
    let paths = STATES
        .iter()
        .fold(
            Git::without_hooks(worktree).args(["rev-parse", "--path-format=absolute"]),
            |ask, (state, _)| ask.args(["--git-path", state]),
        )
        .read()?;
    Ok(paths
        .lines()
        .zip(STATES)
        .find(|(path, _)| Path::new(path).exists())
        .map(|(_, (_, operation))| operation))
}

/// Keeps `snapshot`'s commits under `refs`, which must not be there yet: all of them or none.
pub(crate) fn keep(dir: &Path, refs: &str, snapshot: &Snapshot) -> Result<()> {
    let work = format!("{refs}/work");
    Git::without_hooks(dir)
        .args(["update-ref", &work, &snapshot.work, ""])
        .run()?;
    let Some(staged) = &snapshot.staged else {
        return Ok(());
    };
    Git::without_hooks(dir)
        .args(["update-ref", &format!("{refs}/staged"), staged, ""])
        .run()
        .inspect_err(|_| {
            Git::without_hooks(dir)
                .args(["update-ref", "-d", &work, &snapshot.work])
                .run()
                .ok();
        })
}

/// The snapshot kept under `refs`, the work commit's parent being its tip.
pub(crate) fn kept(dir: &Path, refs: &str) -> Result<Snapshot> {
    let listed = Git::without_hooks(dir)
        .args([
            "for-each-ref",
            "--format=%(refname:lstrip=-1) %(objectname) %(parent)",
            refs,
        ])
        .read()?;
    let (mut work, mut staged) = (None, None);
    for line in listed.lines() {
        match line.split(' ').collect::<Vec<_>>()[..] {
            ["work", commit, tip] => work = Some((commit.to_owned(), tip.to_owned())),
            ["staged", commit, _] => staged = Some(commit.to_owned()),
            _ => {}
        }
    }
    let (work, tip) =
        work.ok_or_else(|| GitError::refused(format!("Nothing is kept under {refs}.")))?;
    Ok(Snapshot { tip, staged, work })
}

/// Removes every ref under `refs`.
pub(crate) fn forget(dir: &Path, refs: &str) -> Result<()> {
    let listed = Git::without_hooks(dir)
        .args(["for-each-ref", "--format=%(refname)", refs])
        .read()?;
    listed.lines().try_for_each(|name| {
        Git::without_hooks(dir)
            .args(["update-ref", "-d", name])
            .run()
    })
}

/// Whether the checkout at `worktree` has a file Git LFS stores, tracked or untracked: asked
/// before anything is staged, which would run LFS's filter on it.
fn has_lfs_files(worktree: &Path) -> Result<bool> {
    let files = Git::without_hooks(worktree)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .args(["--", ":(attr:filter=lfs)"])
        .read()?;
    Ok(!files.is_empty())
}

/// Whether `tree` has a submodule anywhere in it.
fn has_submodules(worktree: &Path, tree: &str) -> Result<bool> {
    let entries = Git::without_hooks(worktree)
        .args(["ls-tree", "-r", "-z", tree])
        .read()?;
    Ok(nul_fields(&entries).any(|entry| entry.starts_with("160000 ")))
}

/// Commits `tree` on `tip` as Koyo, saying `message`.
fn commit(worktree: &Path, tree: &str, tip: &str, message: &str) -> Result<String> {
    let (name, email) = IDENTITY;
    let made = Git::without_hooks(worktree)
        .env("GIT_AUTHOR_NAME", name)
        .env("GIT_AUTHOR_EMAIL", email)
        .env("GIT_COMMITTER_NAME", name)
        .env("GIT_COMMITTER_EMAIL", email)
        .args(["commit-tree", tree, "-p", tip, "-m", message])
        .read()?;
    Ok(made.trim().to_owned())
}

/// An index of Koyo's own beside the person's, in the checkout's git folder: a copy of theirs to
/// stage into, gone when this is.
struct OwnIndex {
    worktree: PathBuf,
    path: PathBuf,
}

impl OwnIndex {
    /// A copy of the index of the checkout at `worktree`; empty if it has none yet.
    fn copied(worktree: &Path) -> Result<OwnIndex> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let theirs = Git::without_hooks(worktree)
            .args(["rev-parse", "--path-format=absolute", "--git-path", "index"])
            .read()?;
        let theirs = Path::new(theirs.trim_end_matches('\n'));
        let name = format!(
            "koyo-{}-{}.index",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let own = OwnIndex {
            worktree: worktree.to_owned(),
            path: theirs.with_file_name(name),
        };
        match std::fs::copy(theirs, &own.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(GitError::refused(
                format!("Couldn't copy the index of {}: {error}", worktree.display()),
            )),
            _ => Ok(own),
        }
    }

    /// Git in the checkout, staging into this index.
    fn git(&self) -> Git {
        Git::without_hooks(&self.worktree).env("GIT_INDEX_FILE", &self.path)
    }
}

impl Drop for OwnIndex {
    fn drop(&mut self) {
        std::fs::remove_file(&self.path).ok();
    }
}
