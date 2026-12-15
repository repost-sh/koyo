//! Removing a worktree and, if the user wants, its branch. Git is asked first what removing
//! would lose for good, and asked again just before removing, so nothing goes that the user
//! wasn't told about.
//!
//! A worktree in a container on a server (`docs/cloud.md` 3.2) is a worktree of the container's
//! own repository, whose branches the server's repository keeps, every one under the worktree's
//! id and its current one as itself too while no other worktree on the server
//! has it checked out. What removing it would lose is what its checkout has, read in the
//! container, and the commits of its branch that nothing else the server's repository keeps
//! holds, counted there once the container's branches and its checked out commit
//! are fetched; those branches stay when the container goes.

use std::collections::HashSet;
use std::path::Path;

use koyo_place::Place;

use crate::command::{Git, GitError, Result, nul_fields};
use crate::create::base_key;
use crate::{Head, Ref, Repo};

/// The refs a server's repository keeps its worktrees' containers' branches under.
const KEPT: &str = "refs/koyo/worktrees";

/// The ref a server's repository keeps the branch `branch` of the container of the worktree `id`
/// under: `refs/koyo/worktrees/<id>/<branch>`.
pub(crate) fn kept_branch(id: &str, branch: &str) -> String {
    format!("{KEPT}/{id}/{branch}")
}

/// The ref a server's repository holds the commit the container of the worktree `id` has checked
/// out under while its removal is counted, which no removal counts as kept.
pub(crate) fn held_head(id: &str) -> String {
    format!("refs/koyo/removing/{id}")
}

/// The refs a server's repository keeps the branch `branch` of the container of the worktree `id`
/// under: as itself too when `as_itself`.
fn kept_refs(id: &str, branch: &str, as_itself: bool) -> Vec<String> {
    let mut kept = vec![kept_branch(id, branch)];
    if as_itself {
        kept.push(Ref::Local(branch.to_owned()).full());
    }
    kept
}

/// What removing a worktree would lose for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    /// What the worktree has checked out, read from the worktree itself.
    pub head: Head,
    /// The commit checked out.
    pub tip: String,
    /// Files with uncommitted changes, untracked files included.
    pub changes: Vec<String>,
    /// Ignored files and folders, which go with the worktree's folder.
    pub ignored: Vec<String>,
    /// Commits that no branch, remote branch or tag holds once the worktree is gone and,
    /// when it has one, its branch deleted. For a detached worktree they go with the worktree.
    pub unmerged: usize,
    /// Whether the branch was made along with its worktree, rather than checked out into it.
    pub made_here: bool,
}

impl Loss {
    /// Whether removing now would lose something `shown` didn't say.
    pub fn exceeds(&self, shown: &Loss) -> bool {
        let shown_changes: HashSet<&String> = shown.changes.iter().collect();
        self.head != shown.head
            || self.tip != shown.tip
            || self.unmerged > shown.unmerged
            || self
                .changes
                .iter()
                .any(|file| !shown_changes.contains(file))
    }
}

impl Repo {
    /// Asks git what removing the worktree at `path` would lose.
    pub fn inspect_removal(&self, path: &Path) -> Result<Loss> {
        let (head, tip) = worktree_head(&self.place, path)?;
        let (changes, ignored) = status(&self.place, path)?;
        let (unmerged, made_here) = match &head {
            Head::Branch(branch) => (
                self.unmerged_commits(branch)?,
                self.recorded_base(branch).is_some(),
            ),
            Head::Detached(commit) => (self.commits_only_in(commit, &[])?, false),
        };
        Ok(Loss {
            head,
            tip,
            changes,
            ignored,
            unmerged,
            made_here,
        })
    }

    /// What removing the worktree at `path` of this repository, a container's, would lose, its
    /// commits counted in `server`, which fetched them ([`Repo::fetch_kept`]) for the worktree
    /// `id`, holding the commit it has checked out, its branch kept as itself too when
    /// `as_itself`.
    pub fn inspect_kept_removal(
        &self,
        path: &Path,
        server: &Repo,
        id: &str,
        as_itself: bool,
    ) -> Result<Loss> {
        let (head, tip) = worktree_head(&self.place, path)?;
        let (changes, ignored) = status(&self.place, path)?;
        let (kept, made_here) = match &head {
            Head::Branch(branch) => (
                kept_refs(id, branch, as_itself),
                self.recorded_base(branch).is_some(),
            ),
            Head::Detached(_) => (Vec::new(), false),
        };
        Ok(Loss {
            head,
            tip,
            changes,
            ignored,
            unmerged: server.commits_only_in(&held_head(id), &kept)?,
            made_here,
        })
    }

    /// Deletes what this repository, a server's, keeps of the branch `branch` of the container of
    /// the worktree `id`, as itself too when `as_itself`, as long as each ref still points at
    /// `tip`: none goes when one doesn't. A ref already gone stays gone.
    pub fn delete_kept(&self, id: &str, branch: &str, as_itself: bool, tip: &str) -> Result<()> {
        let kept = kept_refs(id, branch, as_itself);
        let mut there = Vec::new();
        for kept in &kept {
            match self.tip_of(kept)? {
                Some(current) if current != tip => {
                    return Err(GitError::refused(format!(
                        "{branch} has new commits, so it was kept."
                    )));
                }
                Some(_) => there.push(kept),
                None => {}
            }
        }
        for kept in there {
            (self.git()?).args(["update-ref", "-d", kept, tip]).run()?;
        }
        Ok(())
    }

    /// The commit this repository, a server's, keeps the branch `branch` of the container of the
    /// worktree `id` at, as it last fetched it; none when it keeps no such branch.
    pub fn kept_tip(&self, id: &str, branch: &str) -> Result<Option<String>> {
        self.tip_of(&kept_branch(id, branch))
    }

    /// Lets go of the commit this repository, a server's, held for the removal of the container
    /// of the worktree `id`.
    pub fn forget_held(&self, id: &str) -> Result<()> {
        (self.git()?).args(["update-ref", "-d", &held_head(id)]).run()
    }

    /// The commit the ref `full`, named in full, points at; none when there's no such ref.
    fn tip_of(&self, full: &str) -> Result<Option<String>> {
        let tip = (self.git()?)
            .args(["rev-parse", "--verify", "--quiet", "--end-of-options"])
            .arg(format!("{full}^{{commit}}"))
            .find()?;
        Ok(tip.map(|tip| tip.trim().to_owned()))
    }

    /// Removes the worktree at `path` and, if `delete_branch`, its branch, as long as that
    /// loses no more than `shown`, what [`Repo::inspect_removal`] said when the user was asked.
    /// A worktree already gone, from an earlier try that couldn't delete its branch, is
    /// skipped.
    pub fn remove_worktree(&self, path: &Path, shown: &Loss, delete_branch: bool) -> Result<()> {
        if self.lists(path)? {
            if self.inspect_removal(path)?.exceeds(shown) {
                return Err(GitError::refused(
                    "The worktree changed since you were asked. Look again before deleting it.",
                ));
            }
            let mut remove = self.git()?.args(["worktree", "remove"]);
            if !shown.changes.is_empty() {
                remove = remove.arg("--force");
            }
            remove.arg("--").arg(path).run()?;
        }
        match &shown.head {
            Head::Branch(branch) if delete_branch => self.delete_branch(branch, &shown.tip),
            _ => Ok(()),
        }
    }

    /// Deletes `branch`, merged or not, as long as it still points at `tip`. A branch already
    /// gone stays gone.
    fn delete_branch(&self, branch: &str, tip: &str) -> Result<()> {
        match self.tip(&Ref::Local(branch.to_owned()))? {
            Some(current) if current != tip => Err(GitError::refused(format!(
                "{branch} has new commits, so it was kept."
            ))),
            Some(_) => (self.git()?)
                .args(["branch", "-D", "--", branch])
                .run(),
            None => Ok(()),
        }
    }

    /// How many of `branch`'s commits no other branch, remote branch, tag or container's branch
    /// kept has.
    pub fn unmerged_commits(&self, branch: &str) -> Result<usize> {
        let full = Ref::Local(branch.to_owned()).full();
        self.commits_only_in(&full, std::slice::from_ref(&full))
    }

    /// How many commits up to `tip` no ref but those of `except`, each named in full, holds: no
    /// branch, remote branch or tag, nor a branch of a container kept, which
    /// stays when its container goes.
    pub fn commits_only_in(&self, tip: &str, except: &[String]) -> Result<usize> {
        let mut count = self.git()?.args(["rev-list", "--count", tip, "--not"]);
        let branches = except.iter().filter_map(|full| full.strip_prefix("refs/heads/"));
        for branch in branches {
            count = count.arg(format!("--exclude={branch}"));
        }
        count = count.args(["--branches", "--remotes", "--tags"]);
        for kept in except.iter().filter(|full| full.starts_with(KEPT)) {
            count = count.arg(format!("--exclude={kept}"));
        }
        let count = count.arg(format!("--glob={KEPT}/*")).arg("--").read()?;
        parse_count(&count)
    }

    /// The base a new branch was made from, recorded when Koyo (or Orca, which uses the
    /// same key) created it. A branch without one was there before its worktree.
    pub fn recorded_base(&self, branch: &str) -> Option<String> {
        self.config(&base_key(branch))
    }
}

/// What the worktree at `path`, in `place`, has checked out now, which the last listing may not
/// know yet, and the commit that is.
pub(crate) fn worktree_head(place: &Place, path: &Path) -> Result<(Head, String)> {
    let tip = Git::at(place, path)?.args(["rev-parse", "HEAD"]).read()?;
    let tip = tip.trim().to_owned();
    let branch = Git::at(place, path)?
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .read_optional();
    let head = match branch.as_deref().and_then(Ref::from_full) {
        Some(Ref::Local(branch)) => Head::Branch(branch),
        _ => Head::Detached(tip.clone()),
    };
    Ok((head, tip))
}

/// The uncommitted files of the checkout at `path`, in `place`, and its ignored ones.
pub(crate) fn status(place: &Place, path: &Path) -> Result<(Vec<String>, Vec<String>)> {
    Git::at(place, path)?
        .args(["status", "--porcelain", "-z", "--untracked-files=all"])
        .arg("--ignored=matching")
        .read()
        .map(|output| parse_status(&output))
}

/// Reads `status --porcelain -z`: `XY path` entries, a rename or copy followed by the
/// path it came from, ignored entries marked `!!`.
fn parse_status(output: &str) -> (Vec<String>, Vec<String>) {
    let (mut changes, mut ignored) = (Vec::new(), Vec::new());
    let mut fields = nul_fields(output).filter(|field| !field.is_empty());
    while let Some(entry) = fields.next() {
        let Some((status, path)) = entry.split_at_checked(3) else {
            continue;
        };
        if status.contains(['R', 'C']) {
            fields.next();
        }
        match status {
            "!! " => ignored.push(path.to_owned()),
            _ => changes.push(path.to_owned()),
        }
    }
    (changes, ignored)
}

pub(crate) fn parse_count(output: &str) -> Result<usize> {
    output.trim().parse().map_err(|error| {
        GitError::refused(format!("git counted “{}” commits: {error}.", output.trim()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lists_each_changed_file_once() {
        let output = " M src/lib.rs\0R  new.rs\0old.rs\0?? notes/todo.md\0";
        let (changes, ignored) = parse_status(output);
        assert_eq!(changes, ["src/lib.rs", "new.rs", "notes/todo.md"]);
        assert!(ignored.is_empty());
    }

    #[test]
    fn status_keeps_ignored_files_apart() {
        let (changes, ignored) = parse_status("?? a.txt\0!! .env\0!! node_modules/\0");
        assert_eq!(changes, ["a.txt"]);
        assert_eq!(ignored, [".env", "node_modules/"]);
    }

    #[test]
    fn a_clean_checkout_has_no_changes() {
        assert_eq!(parse_status(""), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_count_git_didnt_give_is_an_error() {
        assert_eq!(parse_count("3\n"), Ok(3));
        assert!(parse_count("").is_err());
    }
}
