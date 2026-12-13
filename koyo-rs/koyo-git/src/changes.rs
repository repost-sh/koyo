//! What a checkout changed since its last commit, as git stages it: what's staged, diffed from
//! the commit to the index, and what isn't, diffed from the index to the files. Read in-process with gitoxide rather than through `git`, so following an agent as
//! it writes costs no process per look, and the files are diffed in parallel.

use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use gix::bstr::BStr;
use gix::diff::blob::pipeline::{Mode, WorktreeRoots};
use gix::diff::blob::platform::prepare_diff::Operation;
use gix::diff::blob::sources::words;
use gix::diff::blob::{Diff, InternedInput, ResourceKind};
use gix::diff::index::Change as IndexChange;
use gix::objs::tree::EntryKind;
use gix::status::index_worktree::Item as WorktreeItem;
use gix::status::index_worktree::iter::Summary;
use gix::status::{Item, Submodule, UntrackedFiles, tree_index::TrackRenames};

use crate::command::{GitError, Result};

/// Files at least this big count no lines rather than being diffed: diffing one costs memory
/// and time the rest of the files are waiting on.
const LARGE_FILE: u64 = 8 << 20;

/// A checkout on this machine, its main one or a linked worktree, opened for reading its changes.
pub struct Checkout {
    pub(crate) repo: gix::ThreadSafeRepository,
    root: PathBuf,
}

/// A file changed since the checkout's last commit: staged, in the index against the commit,
/// or not, on disk against the index. A file partly staged has a change of each.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Change {
    /// Relative to the checkout, with `/` between folders.
    pub path: String,
    pub status: Status,
    pub staged: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Added,
    /// On disk and never added. Only unstaged.
    Untracked,
    Deleted,
    Modified,
    /// Moved from `from`, perhaps changed as well.
    Renamed {
        from: String,
    },
    /// Merging left it with conflict markers to resolve.
    Conflicted,
}

/// A changed file and the lines its change adds and removes, as git counts them. A file that
/// isn't text, is too big to diff, or can't be read counts none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineCounts {
    pub change: Change,
    pub added: u32,
    pub removed: u32,
}

impl Checkout {
    /// The checkout at `path`, which must be the top of a main checkout or a linked worktree.
    pub fn open(path: &Path) -> Result<Checkout> {
        let repo = gix::open(path).map_err(failed)?;
        let root = repo
            .workdir()
            .ok_or_else(|| {
                GitError::refused(format!("{} has no files checked out.", path.display()))
            })?
            .to_owned();
        Ok(Checkout {
            repo: repo.into_sync(),
            root,
        })
    }

    /// The top of the checkout's files.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The checkout's own git folder, with its index and `HEAD`, and the repository's, with
    /// the branches. A main checkout's two are one.
    pub fn git_dirs(&self) -> (PathBuf, PathBuf) {
        let repo = self.repo.to_thread_local();
        (repo.git_dir().to_owned(), repo.common_dir().to_owned())
    }

    /// The files changed since the last commit: the staged ones by path, then the rest by path.
    /// Ignored files and submodules are left out; untracked files are listed each on its own
    /// rather than as their folder, and a conflicted file once, as unstaged.
    pub fn changes(&self) -> Result<Vec<Change>> {
        let repo = self.repo.to_thread_local();
        let items = repo
            .status(gix::progress::Discard)
            .map_err(failed)?
            .untracked_files(UntrackedFiles::Files)
            .index_worktree_submodules(Submodule::Given {
                ignore: gix::submodule::config::Ignore::All,
                check_dirty: false,
            })
            .index_worktree_rewrites(gix::diff::Rewrites::default())
            .tree_index_track_renames(TrackRenames::Given(gix::diff::Rewrites::default()))
            .into_iter(None)
            .map_err(failed)?;

        let mut staged = Vec::new();
        let mut unstaged = Vec::new();
        for item in items {
            let item = item.map_err(failed)?;
            let path = item.location().to_string();
            let (status, staged_or_not) = match item {
                Item::TreeIndex(change) => {
                    let status = match change {
                        IndexChange::Addition { .. } | IndexChange::Rewrite { copy: true, .. } => {
                            Status::Added
                        }
                        IndexChange::Deletion { .. } => Status::Deleted,
                        IndexChange::Modification { .. } => Status::Modified,
                        IndexChange::Rewrite {
                            source_location, ..
                        } => Status::Renamed {
                            from: source_location.to_string(),
                        },
                    };
                    (status, &mut staged)
                }
                Item::IndexWorktree(item) => {
                    let status = match (&item, item.summary()) {
                        (_, None) => continue,
                        (WorktreeItem::Rewrite { source, .. }, Some(Summary::Renamed)) => {
                            Status::Renamed {
                                from: source.rela_path().to_string(),
                            }
                        }
                        (_, Some(Summary::Removed)) => Status::Deleted,
                        (_, Some(Summary::Added | Summary::Copied)) => Status::Untracked,
                        (_, Some(Summary::IntentToAdd)) => Status::Added,
                        (_, Some(Summary::Conflict)) => Status::Conflicted,
                        (_, Some(_)) => Status::Modified,
                    };
                    (status, &mut unstaged)
                }
            };
            staged_or_not.push((path, status));
        }

        let conflicted: HashSet<String> = (unstaged.iter())
            .filter(|(_, status)| *status == Status::Conflicted)
            .map(|(path, _)| path.clone())
            .collect();
        staged.retain(|(path, _)| !conflicted.contains(path));
        let mut seen = HashSet::new();
        unstaged
            .retain(|(path, status)| *status != Status::Conflicted || seen.insert(path.clone()));
        staged.sort_by(|a, b| a.0.cmp(&b.0));
        unstaged.sort_by(|a, b| a.0.cmp(&b.0));
        let changes = |list: Vec<(String, Status)>, staged: bool| {
            (list.into_iter()).map(move |(path, status)| Change {
                path,
                status,
                staged,
            })
        };
        Ok(changes(staged, true)
            .chain(changes(unstaged, false))
            .collect())
    }

    /// The lines each of `changes` adds and removes, in their order, read on as many threads as
    /// there are cores. A file that can't be read counts none rather than failing the rest; one
    /// whose change undid itself, which only reading it can tell, is left out.
    pub fn line_counts(&self, changes: &[Change]) -> Vec<LineCounts> {
        let threads = std::thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .min(changes.len())
            .max(1);
        let next = AtomicUsize::new(0);
        let mut counted: Vec<(usize, LineCounts)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| scope.spawn(|| self.count_next(changes, &next)))
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| {
                    worker
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        counted.sort_by_key(|(index, _)| *index);
        counted.into_iter().map(|(_, counts)| counts).collect()
    }

    /// Counts the lines of the `next` of `changes` until there are none left, saying where
    /// each came in them.
    fn count_next(&self, changes: &[Change], next: &AtomicUsize) -> Vec<(usize, LineCounts)> {
        let repo = self.repo.to_thread_local();
        let mut prepared = Sides::new(&repo, &self.root);
        let mut counted = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(change) = changes.get(index) else {
                return counted;
            };
            let read = match &mut prepared {
                Ok(sides) => {
                    let read = count_file(&repo, sides, &self.root, change);
                    sides.clear();
                    read.map_err(|error| error.message)
                }
                Err(error) => Err(error.message.clone()),
            };
            let lines = read.unwrap_or_else(|reason| {
                log::debug!("{} couldn't be read, so counts no lines: {reason}", change.path);
                Some((0, 0))
            });
            if let Some((added, removed)) = lines {
                let change = change.clone();
                counted.push((
                    index,
                    LineCounts {
                        change,
                        added,
                        removed,
                    },
                ));
            }
        }
    }
}

/// What a thread diffs files from: the commit, the index, and a cache of the sides read for
/// each kind of change.
struct Sides<'repo> {
    head: gix::Tree<'repo>,
    index: gix::worktree::Index,
    /// Reads both sides from the repository.
    staged: gix::diff::blob::Platform,
    /// Reads the new side from the files.
    unstaged: gix::diff::blob::Platform,
}

impl<'repo> Sides<'repo> {
    fn new(repo: &'repo gix::Repository, root: &Path) -> Result<Self> {
        let cache = |new_root: Option<PathBuf>| {
            let mut cache = repo
                .diff_resource_cache(
                    Mode::ToGit,
                    WorktreeRoots {
                        old_root: None,
                        new_root,
                    },
                )
                .map_err(failed)?;
            cache.filter.options.large_file_threshold_bytes = LARGE_FILE;
            Ok::<_, GitError>(cache)
        };
        Ok(Sides {
            head: head_tree(repo)?,
            index: repo.index_or_empty().map_err(failed)?,
            staged: cache(None)?,
            unstaged: cache(Some(root.to_owned()))?,
        })
    }

    /// The blob at `path` in the commit and its kind, if it's there.
    fn in_head(&self, path: &str) -> Result<Option<(gix::ObjectId, EntryKind)>> {
        let entry = self.head.lookup_entry_by_path(path).map_err(failed)?;
        Ok(entry.map(|entry| (entry.object_id(), entry.mode().kind())))
    }

    /// The blob at `path` in the index and its kind, if it's there.
    fn in_index(&self, path: &str) -> Option<(gix::ObjectId, EntryKind)> {
        let entry = self.index.entry_by_path(path.into())?;
        Some((entry.id, entry.mode.to_tree_entry_mode()?.kind()))
    }

    /// Each file's sides are read once; keeping them would only grow.
    fn clear(&mut self) {
        self.staged.clear_resource_cache_keep_allocation();
        self.unstaged.clear_resource_cache_keep_allocation();
    }
}

/// The lines `change` adds and removes: staged, from the commit to the index; unstaged, from
/// the index to its file under `root`. None where a side isn't text or is too big to diff;
/// `None` if, read in full, the change undid itself.
fn count_file(
    repo: &gix::Repository,
    sides: &mut Sides<'_>,
    root: &Path,
    change: &Change,
) -> Result<Option<(u32, u32)>> {
    let old_path = match &change.status {
        Status::Renamed { from } => from.as_str(),
        _ => change.path.as_str(),
    };
    let null = repo.object_hash().null();
    let missing = (null, EntryKind::Blob);
    let old = match (change.staged, &change.status) {
        (_, Status::Added | Status::Untracked) => None,
        (true, _) | (false, Status::Conflicted) => sides.in_head(old_path)?,
        (false, _) => sides.in_index(old_path),
    };
    let (old_id, old_kind) = old.unwrap_or(missing);
    let new = match (change.staged, &change.status) {
        (true, Status::Deleted) => missing,
        (true, _) => sides.in_index(&change.path).unwrap_or(missing),
        (false, _) => match root.join(&change.path).symlink_metadata() {
            Ok(meta) if meta.is_symlink() => (null, EntryKind::Link),
            Ok(meta) if is_executable(&meta) => (null, EntryKind::BlobExecutable),
            _ => missing,
        },
    };
    let (new_id, new_kind) = new;
    let cache = if change.staged {
        &mut sides.staged
    } else {
        &mut sides.unstaged
    };
    cache
        .set_resource(
            old_id,
            old_kind,
            old_path.into(),
            ResourceKind::OldOrSource,
            &repo.objects,
        )
        .map_err(failed)?;
    let new_path: &BStr = change.path.as_str().into();
    cache
        .set_resource(
            new_id,
            new_kind,
            new_path,
            ResourceKind::NewOrDestination,
            &repo.objects,
        )
        .map_err(failed)?;

    let outcome = cache.prepare_diff().map_err(failed)?;
    let algorithm = match outcome.operation {
        Operation::InternalDiff { algorithm } => algorithm,
        Operation::ExternalCommand { .. } => gix::diff::blob::Algorithm::Histogram,
        Operation::SourceOrDestinationIsBinary => return Ok(Some((0, 0))),
    };
    let mut input = InternedInput::default();
    input.update_before(lines(outcome.old.data.as_slice().unwrap_or_default()));
    input.update_after(lines(outcome.new.data.as_slice().unwrap_or_default()));
    let diff = Diff::compute(algorithm, &input);
    let counts = (diff.count_additions(), diff.count_removals());
    if counts == (0, 0) && change.status == Status::Modified && old_kind == new_kind {
        return Ok(None);
    }
    Ok(Some(counts))
}

/// The lines of `text`, without their `\n` or `\r\n`: what the counts compare.
fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split_inclusive(|byte| *byte == b'\n').map(|line| {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        line.strip_suffix(b"\r").unwrap_or(line)
    })
}

#[cfg(unix)]
fn is_executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &std::fs::Metadata) -> bool {
    false
}

/// Lines longer than this are marked whole rather than word by word.
const LONGEST_WORD_DIFF: usize = 2000;

/// Pairs sharing less than this percentage of their text are marked whole: marking nearly every
/// word says less than marking none.
const MIN_SHARED_PERCENT: usize = 30;

/// The byte ranges of the words that differ, in the old line and in the new.
pub type ChangedWords = (Vec<Range<usize>>, Vec<Range<usize>>);

/// Where a removed line and the added line that replaced it differ, as byte ranges in each. A
/// run of changed words with only spaces between them is one range. `None` if the lines share
/// too little, or are too long, for marking words to help.
pub fn changed_words(old: &str, new: &str) -> Option<ChangedWords> {
    if old.len() > LONGEST_WORD_DIFF || new.len() > LONGEST_WORD_DIFF {
        return None;
    }
    let (old_words, new_words): (Vec<&str>, Vec<&str>) =
        (words(old).collect(), words(new).collect());
    let mut input = InternedInput::default();
    input.update_before(old_words.iter().copied());
    input.update_after(new_words.iter().copied());
    let mut diff = Diff::compute(gix::diff::blob::Algorithm::Myers, &input);
    diff.postprocess_no_heuristic(&input);

    let ranges = |text: &str, words: &[&str], changed: &dyn Fn(u32) -> bool| {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut start = 0;
        for (index, word) in (0..).zip(words) {
            let end = start + word.len();
            if changed(index) {
                match ranges.last_mut() {
                    Some(last) if text[last.end..start].bytes().all(|byte| byte == b' ') => {
                        last.end = end;
                    }
                    _ => ranges.push(start..end),
                }
            }
            start = end;
        }
        ranges
    };
    let old_ranges = ranges(old, &old_words, &|index| diff.is_removed(index));
    let new_ranges = ranges(new, &new_words, &|index| diff.is_added(index));
    let changed: usize = old_ranges
        .iter()
        .chain(&new_ranges)
        .map(ExactSizeIterator::len)
        .sum();
    let total = (old.len() + new.len()).max(1);
    let shared = 100 * changed <= (100 - MIN_SHARED_PERCENT) * total;
    shared.then_some((old_ranges, new_ranges))
}

/// The tree of the checked-out commit, empty before the first commit.
fn head_tree(repo: &gix::Repository) -> Result<gix::Tree<'_>> {
    let id = repo.head_tree_id_or_empty().map_err(failed)?;
    repo.find_tree(id).map_err(failed)
}

pub(crate) fn failed(error: impl std::fmt::Display) -> GitError {
    GitError::refused(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_split_on_newlines_without_their_endings() {
        let split: Vec<&[u8]> = lines(b"a\r\nb\n\nc").collect();
        assert_eq!(split, [&b"a"[..], b"b", b"", b"c"]);
        assert_eq!(lines(b"a\n").count(), 1);
        assert_eq!(lines(b"").count(), 0);
    }

    #[test]
    #[expect(
        clippy::single_range_in_vec_init,
        reason = "one range of bytes, not its numbers"
    )]
    fn a_changed_word_is_marked_on_both_sides() {
        let (old, new) = changed_words("let x = 1;", "let total = 1;").unwrap();
        assert_eq!(old, [4..5]);
        assert_eq!(new, [4..9]);
    }

    #[test]
    #[expect(
        clippy::single_range_in_vec_init,
        reason = "one range of bytes, not its numbers"
    )]
    fn changed_words_with_only_spaces_between_are_one_range() {
        let (old, new) = changed_words("fn a b c(x)", "fn d e f(x)").unwrap();
        assert_eq!(old, [3..8]);
        assert_eq!(new, [3..8]);
    }

    #[test]
    fn lines_with_little_in_common_are_marked_whole() {
        assert_eq!(changed_words("struct Payment {", "// nothing alike"), None);
        assert_eq!(changed_words(&"a".repeat(3000), "b"), None);
    }
}
