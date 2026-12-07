//! A worktree's work as commits (`docs/hosts.md` 4.3, step 4): its working tree as it is,
//! ignored files left out, and what is staged, each committed on top of its branch's tip through
//! an index of Koyo's own, so the person's index and their `git status` stay as they were. The
//! commits are kept under refs of the move that takes them to another host, or of the copy a
//! worktree leaves parked on one, which a ref of their own holds for as long as they're needed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::Repo;
use crate::command::{Git, GitError, Result, nul_fields};
use crate::hookless::Hookless;
use crate::refusal::{MoveError, Operation, Refusal};

/// The name and address a snapshot is committed under, since a host may have no identity of the
/// person's set up.
const IDENTITY: (&str, &str) = ("Koyo", "moves@koyo.codes");

/// The files in a checkout's git folder that say an operation is under way, and which.
const UNDER_WAY: [(&str, Operation); 5] = [
    ("MERGE_HEAD", Operation::Merge),
    ("rebase-merge", Operation::Rebase),
    ("rebase-apply", Operation::Rebase),
    ("CHERRY_PICK_HEAD", Operation::CherryPick),
    ("REVERT_HEAD", Operation::Revert),
];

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
    /// Snapshots the worktree at `worktree` and keeps the commits under the refs of the move
    /// `id` until [`Repo::forget_move`]. Refused, changing nothing, while an operation is under
    /// way, or when the worktree has submodules or Git LFS files.
    pub fn snapshot(&self, worktree: &Path, id: &str) -> std::result::Result<Snapshot, MoveError> {
        let hookless = Hookless::read(&self.path)?;
        let state = State::read(&hookless, worktree)?;
        if let Some(operation) = state.under_way {
            return Err(MoveError::Refused(Refusal::UnderWay(operation)));
        }
        if has_lfs_files(&hookless, worktree)? {
            return Err(MoveError::Refused(Refusal::LfsFiles));
        }
        let held = held(&hookless, worktree, &state)?;
        if has_submodules(&hookless, worktree, &held)? {
            return Err(MoveError::Refused(Refusal::Submodules));
        }
        let commit =
            |tree: &str, message: &str| commit(&hookless, worktree, tree, &state.tip, message);
        let work = commit(&held.work, "The working tree, as it moved.")?;
        let staged = (held.staged != state.tip_tree)
            .then(|| commit(&held.staged, "What was staged, as it moved."))
            .transpose()?;
        let snapshot = Snapshot {
            tip: state.tip,
            staged,
            work,
        };
        keep(&hookless, &self.path, &move_refs(id), &snapshot)?;
        Ok(snapshot)
    }

    /// Removes the refs the move `id` kept its commits under here: once the move has turned
    /// over, or to undo [`Repo::snapshot`] or [`Repo::fetch_move`].
    pub fn forget_move(&self, id: &str) -> Result<()> {
        forget(&Hookless::read(&self.path)?, &self.path, &move_refs(id))
    }
}

/// Where the move `id` keeps its commits, on both hosts.
pub(crate) fn move_refs(id: &str) -> String {
    format!("refs/koyo/moves/{id}")
}

/// A checkout as one `rev-parse` reads it: the operation under way in it, where its index is,
/// and the commit it has checked out, with that commit's tree.
pub(crate) struct State {
    pub under_way: Option<Operation>,
    index: PathBuf,
    pub tip: String,
    tip_tree: String,
}

impl State {
    /// The checkout at `worktree` as it is now.
    pub(crate) fn read(hookless: &Hookless, worktree: &Path) -> Result<State> {
        let answer = asking_under_way(hookless.git(worktree))
            .args(["--git-path", "index", "HEAD^{commit}", "HEAD^{tree}", "--"])
            .read()?;
        let lines: Vec<&str> = answer.lines().collect();
        let Some((states, [index, tip, tip_tree, ..])) = lines.split_at_checked(UNDER_WAY.len())
        else {
            return Err(GitError::refused(format!(
                "git didn't say what {} holds.",
                worktree.display()
            )));
        };
        Ok(State {
            under_way: under_way_at(states),
            index: PathBuf::from(index),
            tip: (*tip).to_owned(),
            tip_tree: (*tip_tree).to_owned(),
        })
    }
}

/// What a checkout holds besides its tip: the tree its index stages, and its working tree's,
/// ignored files left out.
pub(crate) struct Held {
    pub staged: String,
    pub work: String,
}

/// Reads what the checkout at `worktree`, as `state` says it is, holds. Its files are written
/// into the repository as objects, through an index of Koyo's own, and nothing the person sees
/// changes.
pub(crate) fn held(hookless: &Hookless, worktree: &Path, state: &State) -> Result<Held> {
    let index = OwnIndex::copied(worktree, &state.index)?;
    let staged = index.git(hookless).arg("write-tree").read()?;
    index.git(hookless).args(["add", "--all"]).run()?;
    let work = index.git(hookless).arg("write-tree").read()?;
    Ok(Held {
        staged: staged.trim().to_owned(),
        work: work.trim().to_owned(),
    })
}

/// The operation under way in the checkout at `worktree`, whatever it has checked out.
pub(crate) fn under_way(hookless: &Hookless, worktree: &Path) -> Result<Option<Operation>> {
    let paths = asking_under_way(hookless.git(worktree)).read()?;
    Ok(under_way_at(&paths.lines().collect::<Vec<_>>()))
}

/// A `rev-parse` with `git`, asked first where each file of [`UNDER_WAY`] is.
fn asking_under_way(git: Git) -> Git {
    (UNDER_WAY.iter()).fold(
        git.args(["rev-parse", "--path-format=absolute"]),
        |ask, (file, _)| ask.args(["--git-path", file]),
    )
}

/// The operation under way, from the `paths` of [`UNDER_WAY`]'s files that
/// [`asking_under_way`] printed, in order.
fn under_way_at(paths: &[&str]) -> Option<Operation> {
    (paths.iter().zip(UNDER_WAY))
        .find(|(path, _)| Path::new(path).exists())
        .map(|(_, (_, operation))| operation)
}

/// Keeps `snapshot`'s commits under `refs`, which must not be there yet: all of them or none.
pub(crate) fn keep(hookless: &Hookless, dir: &Path, refs: &str, snapshot: &Snapshot) -> Result<()> {
    let work = format!("{refs}/work");
    hookless
        .git(dir)
        .args(["update-ref", &work, &snapshot.work, ""])
        .run()?;
    let Some(staged) = &snapshot.staged else {
        return Ok(());
    };
    hookless
        .git(dir)
        .args(["update-ref", &format!("{refs}/staged"), staged, ""])
        .run()
        .inspect_err(|_| {
            hookless
                .git(dir)
                .args(["update-ref", "-d", &work, &snapshot.work])
                .run()
                .ok();
        })
}

/// The snapshot kept under `refs`, the work commit's parent being its tip; `None` when none is.
pub(crate) fn kept(hookless: &Hookless, dir: &Path, refs: &str) -> Result<Option<Snapshot>> {
    let listed = hookless
        .git(dir)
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
    Ok(work.map(|(work, tip)| Snapshot { tip, staged, work }))
}

/// Removes every ref under `refs`.
pub(crate) fn forget(hookless: &Hookless, dir: &Path, refs: &str) -> Result<()> {
    let listed = hookless
        .git(dir)
        .args(["for-each-ref", "--format=%(refname)", refs])
        .read()?;
    listed
        .lines()
        .try_for_each(|name| hookless.git(dir).args(["update-ref", "-d", name]).run())
}

/// Whether the checkout at `worktree` has a file Git LFS stores, tracked or untracked: asked
/// before anything is staged, which would run LFS's filter on it.
fn has_lfs_files(hookless: &Hookless, worktree: &Path) -> Result<bool> {
    let files = hookless
        .git(worktree)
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

/// Whether what `held` stages or its working tree has a submodule anywhere: the staged tree read
/// whole, and of the working tree only what differs from it.
fn has_submodules(hookless: &Hookless, worktree: &Path, held: &Held) -> Result<bool> {
    let staged = hookless
        .git(worktree)
        .args(["ls-tree", "-r", "-z", &held.staged])
        .read()?;
    if nul_fields(&staged).any(|entry| entry.starts_with("160000 ")) {
        return Ok(true);
    }
    if held.work == held.staged {
        return Ok(false);
    }
    let differs = hookless
        .git(worktree)
        .args(["diff-tree", "-r", "-z", &held.staged, &held.work])
        .read()?;
    Ok(nul_fields(&differs)
        .step_by(2)
        .any(|entry| entry.split(' ').nth(1) == Some("160000")))
}

/// Commits `tree` on `tip` as Koyo, saying `message`.
fn commit(
    hookless: &Hookless,
    worktree: &Path,
    tree: &str,
    tip: &str,
    message: &str,
) -> Result<String> {
    let (name, email) = IDENTITY;
    let made = hookless
        .git(worktree)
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
    /// A copy of `theirs`, the index of the checkout at `worktree`; empty if it has none yet.
    fn copied(worktree: &Path, theirs: &Path) -> Result<OwnIndex> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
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

    /// Git in the checkout, with `hookless`'s settings, staging into this index.
    fn git(&self, hookless: &Hookless) -> Git {
        hookless
            .git(&self.worktree)
            .env("GIT_INDEX_FILE", &self.path)
    }
}

impl Drop for OwnIndex {
    fn drop(&mut self) {
        std::fs::remove_file(&self.path).ok();
    }
}
