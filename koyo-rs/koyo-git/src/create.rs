//! Making a worktree: naming its folder and branch, then `git worktree add`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use koyo_place::Place;

use crate::command::{Git, GitError, Result};
use crate::{Head, Ref, Repo, Worktree, files, real_path};

/// How many numbered variants of a name to try before giving up on it.
const MAX_SUFFIX: usize = 100;

/// What a new worktree checks out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// A new branch from `base`, named after the worktree and put under `prefix/` if given.
    NewBranch { base: Ref, prefix: Option<String> },
    /// A branch that already exists. A remote branch is checked out on a local branch of the
    /// same name: the existing one if there is one, else a new one tracking the remote.
    Existing(Ref),
}

#[derive(Clone, Debug)]
pub struct NewWorktree {
    /// What the user called it. Its slug names the folder and a new branch; left empty for an
    /// existing branch, the branch's own name does.
    pub name: String,
    pub start: Start,
    /// The folder this repository's worktrees go in.
    pub parent: PathBuf,
}

impl NewWorktree {
    /// What the folder, and a new branch, are named after: the slug of `name`, or of the last
    /// part of an existing branch's name when `name` is empty. Empty if neither has a slug.
    pub fn slug(&self) -> String {
        match (&self.start, self.name.trim()) {
            (Start::Existing(branch), "") => {
                slugify(branch.branch().rsplit('/').next().unwrap_or(""))
            }
            (_, name) => slugify(name),
        }
    }

    /// The branch the worktree checks out. A new branch may yet get a number, if this one is
    /// taken.
    pub fn branch(&self) -> String {
        match &self.start {
            Start::NewBranch { prefix, .. } => prefixed(prefix.as_deref(), &self.slug()),
            Start::Existing(branch) => branch.branch().to_owned(),
        }
    }
}

impl Repo {
    /// Creates the worktree and returns it. A new branch and the folder get the first of
    /// `name`, `name-2`, `name-3`… that no branch, remote branch or folder already has.
    pub fn create_worktree(&self, new: &NewWorktree) -> Result<Worktree> {
        self.make_worktree(new, None)
    }

    /// Creates the worktree as [`Repo::create_worktree`] does, its start read on another host
    /// and fetched here at `tip` ([`Repo::fetch_base_through`]): a new branch starts at `tip`,
    /// and so does an existing branch this repository hasn't, tracking the remote branch it
    /// names; one this repository has is checked out as it is.
    pub fn create_worktree_at(&self, new: &NewWorktree, tip: &str) -> Result<Worktree> {
        self.make_worktree(new, Some(tip))
    }

    /// Creates the worktree in the folder `path`, its start at `tip`, which this repository has
    /// ([`Repo::take_base`]): a worktree in a container on a server, whose folder is its
    /// container's (`docs/cloud.md` C11). A new branch is named after the worktree, with no
    /// number, and an existing branch is made here at `tip`, tracking the remote branch it
    /// names; git refuses either when this repository has it already.
    pub fn create_worktree_in(&self, new: &NewWorktree, path: &Path, tip: &str) -> Result<Worktree> {
        if new.slug().is_empty() {
            return Err(GitError::refused("Give the worktree a name."));
        }
        let branch = new.branch();
        if !self.valid_branch(&branch)? {
            return Err(GitError::refused(format!(
                "“{branch}” can't be a branch name."
            )));
        }
        let add = self.git().args(["worktree", "add", "--quiet"]);
        match &new.start {
            Start::NewBranch { base, .. } => {
                add.args(["--no-track", "-b", &branch, "--"])
                    .arg(path)
                    .arg(tip)
                    .run()?;
                (self.git())
                    .args(["config", &base_key(&branch), &base.to_string()])
                    .run()?;
            }
            Start::Existing(start) => {
                add.args(["-b", &branch, "--"]).arg(path).arg(tip).run()?;
                if let Ref::Remote {
                    remote,
                    branch: name,
                } = start
                {
                    self.track(&branch, remote, name)?;
                }
            }
        }
        Ok(Worktree {
            path: real_path(&self.place, path),
            head: Head::Branch(branch),
            is_main: false,
        })
    }

    /// Creates the worktree, from `tip` when its start was fetched from another host.
    fn make_worktree(&self, new: &NewWorktree, tip: Option<&str>) -> Result<Worktree> {
        let slug = new.slug();
        if slug.is_empty() {
            return Err(GitError::refused("Give the worktree a name."));
        }
        let all_taken = || GitError::refused(format!("Every name like “{slug}” is taken."));
        files::make_folders(&self.place, &new.parent)?;
        let tried: Vec<String> = names(&slug).collect();
        let tried: Vec<&str> = tried.iter().map(String::as_str).collect();
        let there = files::exist(&self.place, &new.parent, &tried)?;
        let present: HashSet<&str> = (tried.iter().zip(there))
            .filter_map(|(name, there)| there.then_some(*name))
            .collect();
        let folder_taken = |folder: &str| present.contains(folder);

        let (path, branch) = match &new.start {
            Start::NewBranch { base, prefix } => {
                if tip.is_none() {
                    self.fetch_branch(base)?;
                }
                let branches: HashSet<String> = self
                    .branches()?
                    .iter()
                    .map(|r| r.branch().to_owned())
                    .collect();
                let prefix = prefix.as_deref();
                let folder = free_folder(&slug, |folder| {
                    folder_taken(folder) || branches.contains(&prefixed(prefix, folder))
                })
                .ok_or_else(all_taken)?;
                let branch = prefixed(prefix, &folder);
                if !self.valid_branch(&branch)? {
                    return Err(GitError::refused(format!(
                        "“{branch}” can't be a branch name."
                    )));
                }
                let path = new.parent.join(folder);
                (self.git())
                    .args(["worktree", "add", "--no-track", "-b", &branch, "--"])
                    .arg(&path)
                    .arg(tip.map_or_else(|| base.full(), str::to_owned))
                    .run()?;
                (self.git())
                    .args(["config", &base_key(&branch), &base.to_string()])
                    .run()
                    .ok();
                (path, branch)
            }
            Start::Existing(start) => {
                let folder = free_folder(&slug, folder_taken).ok_or_else(all_taken)?;
                let path = new.parent.join(folder);
                let branch = start.branch().to_owned();
                let has_local = self.tip(&Ref::Local(branch.clone()))?.is_some();
                let add = self.git().args(["worktree", "add"]);
                if has_local {
                    add.arg("--").arg(&path).arg(&branch).run()?;
                } else if let Some(tip) = tip {
                    add.args(["-b", &branch, "--"]).arg(&path).arg(tip).run()?;
                    if let Ref::Remote {
                        remote,
                        branch: name,
                    } = start
                    {
                        self.track(&branch, remote, name)?;
                    }
                } else {
                    self.fetch_branch(start)?;
                    add.args(["--track", "-b", &branch, "--"])
                        .arg(&path)
                        .arg(start.full())
                        .run()?;
                }
                (path, branch)
            }
        };
        Ok(Worktree {
            path: real_path(&self.place, &path),
            head: Head::Branch(branch),
            is_main: false,
        })
    }

    /// Has the local branch `branch` track `remote`'s branch `name`, as `--track` does.
    fn track(&self, branch: &str, remote: &str, name: &str) -> Result<()> {
        (self.git())
            .args(["config", &format!("branch.{branch}.remote"), remote])
            .run()?;
        (self.git())
            .args(["config", &format!("branch.{branch}.merge")])
            .arg(format!("refs/heads/{name}"))
            .run()
    }

    /// Brings a remote branch up to date before it is checked out or branched from. Offline,
    /// the copy already fetched will do.
    pub(crate) fn fetch_branch(&self, branch: &Ref) -> Result<()> {
        let Ref::Remote {
            remote,
            branch: name,
        } = branch
        else {
            return Ok(());
        };
        match fetch_remote_branch(&self.place, &self.path, remote, name) {
            Err(error) if !matches!(self.tip(branch), Ok(Some(_))) => Err(error),
            _ => Ok(()),
        }
    }

    /// What to put before new branch names: the GitHub user git's config or the GitHub CLI, this
    /// machine's, knows, if it makes a valid branch prefix.
    pub fn user_branch_prefix(&self) -> Option<String> {
        let user = self
            .config("github.user")
            .or_else(|| self.config("user.username"))
            .or_else(|| github_cli_user(&self.path))?;
        self.valid_branch(&format!("{user}/x"))
            .unwrap_or(false)
            .then_some(user)
    }

    /// Whether git takes `name` as a branch name.
    fn valid_branch(&self, name: &str) -> Result<bool> {
        (self.git())
            .args(["check-ref-format", "--branch", name])
            .succeeds()
    }
}

/// The config key under which a branch's base is remembered. Orca uses the same one.
pub(crate) fn base_key(branch: &str) -> String {
    format!("branch.{branch}.base")
}

/// The user the GitHub CLI is signed in as, from its own config: no network involved.
fn github_cli_user(dir: &Path) -> Option<String> {
    let user = Git::github_cli(dir).ok()?;
    user.args(["config", "get", "-h", "github.com", "user"])
        .read_optional()
}

/// Brings the copy of `remote`'s `branch` in the repository at `dir`, in `place`, up to date.
pub(crate) fn fetch_remote_branch(
    place: &Place,
    dir: &Path,
    remote: &str,
    branch: &str,
) -> Result<()> {
    Git::at(place, dir)
        .args(["fetch", "--quiet", "--no-tags", "--no-auto-gc", remote])
        .arg(format!(
            "+refs/heads/{branch}:refs/remotes/{remote}/{branch}"
        ))
        .run()
}

/// Turns what the user typed into a folder and branch name: lowercase, with every run of
/// characters other than letters, digits, `.`, `_` and `-` made one `-`, and nothing git
/// refuses in a branch name (`..`, leading or trailing `.` and `-`, a `.lock` ending).
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        let c = if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') {
            c
        } else {
            '-'
        };
        let repeated = matches!(c, '-' | '.') && slug.ends_with(c);
        if !repeated {
            slug.push(c);
        }
    }
    let mut slug = slug.trim_matches(['-', '.']);
    while let Some(stem) = slug.strip_suffix(".lock") {
        slug = stem.trim_end_matches(['-', '.']);
    }
    slug.to_owned()
}

fn prefixed(prefix: Option<&str>, name: &str) -> String {
    match prefix {
        Some(prefix) => format!("{prefix}/{name}"),
        None => name.to_owned(),
    }
}

/// The first of `slug`, `slug-2`… that isn't `taken`.
pub fn free_folder(slug: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
    names(slug).find(|folder| !taken(folder))
}

/// The names [`free_folder`] tries, in order: `slug`, `slug-2`…
fn names(slug: &str) -> impl Iterator<Item = String> + '_ {
    (1..=MAX_SUFFIX).map(move |n| match n {
        1 => slug.to_owned(),
        n => format!("{slug}-{n}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_lowercase_and_dashed() {
        assert_eq!(slugify("Fix Payout Retries!"), "fix-payout-retries");
        assert_eq!(slugify("  feat/new  thing  "), "feat-new-thing");
        assert_eq!(slugify("v1.2_rc"), "v1.2_rc");
        assert_eq!(slugify("Ünïcode ok"), "ünïcode-ok");
    }

    #[test]
    fn slugs_avoid_what_git_refuses() {
        assert_eq!(slugify("a..b"), "a.b");
        assert_eq!(slugify(".hidden-"), "hidden");
        assert_eq!(slugify("config.lock"), "config");
        assert_eq!(slugify("x.lock.lock"), "x");
        assert_eq!(slugify("!!!"), "");
    }

    #[test]
    fn taken_names_get_the_next_free_number() {
        let taken = ["payouts", "payouts-2"];
        let name = free_folder("payouts", |folder| taken.contains(&folder));
        assert_eq!(name.as_deref(), Some("payouts-3"));
    }

    #[test]
    fn an_unnamed_existing_branch_names_its_folder_after_itself() {
        let new = NewWorktree {
            name: " ".into(),
            start: Start::Existing(Ref::Remote {
                remote: "origin".into(),
                branch: "me/Fix-Retries".into(),
            }),
            parent: "/work".into(),
        };
        assert_eq!(new.slug(), "fix-retries");
        assert_eq!(new.branch(), "me/Fix-Retries");
    }

    #[test]
    fn a_new_branch_goes_under_its_prefix() {
        let new = NewWorktree {
            name: "Fix Retries".into(),
            start: Start::NewBranch {
                base: Ref::Local("main".into()),
                prefix: Some("me".into()),
            },
            parent: "/work".into(),
        };
        assert_eq!(new.branch(), "me/fix-retries");
    }

    #[test]
    fn names_run_out_eventually() {
        assert_eq!(free_folder("x", |_| true), None);
    }
}
