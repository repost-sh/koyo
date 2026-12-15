//! Git for Koyo: runs the `git` command line and reads what it prints into typed values.
//! Nothing here knows about the UI, and every call blocks until git is done, so the app makes
//! them off its main thread.
//!
//! Git runs, and its own files are read and written, where the checkout is, its [`Place`]
//! (`docs/cloud.md` 3.3): this machine, or the checkout's container, through Incus. A [`Repo`]
//! carries its place, as a container's repository isn't in its checkout's folder (3.2).

#![warn(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

mod arrive;
mod carry;
mod changes;
mod command;
mod create;
mod environment;
mod files;
mod head;
mod hookless;
mod key;
mod merge;
mod offered;
mod parked;
mod pipe;
mod publish;
mod refs;
mod refusal;
mod relay;
mod remove;
mod signature;
mod snapshot;
mod worktree;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

pub use arrive::Arrival;
pub use changes::{Change, ChangedWords, Checkout, LineCounts, Status, changed_words};
use command::Git;
pub use command::{GitError, Result};
pub use carry::{CarriedFile, write_files};
pub use create::{NewWorktree, Start, free_folder};
pub use environment::{
    Environment, EnvironmentCommit, Kept, environment_in, tracked, tracked_named,
};
pub use files::exists;
use files::real_path;
pub use head::HeadAt;
pub use key::remote_key;
pub use pipe::PROTOCOL;
pub use koyo_place::Place;
pub use merge::Merged;
pub use offered::{OfferedFile, offered_files};
pub use publish::{Published, PullRequest, PullRequestState};
pub use refs::Ref;
pub use refusal::{MoveError, Operation, Refusal};
pub use relay::relay;
pub use remove::Loss;
pub use signature::Signature;
pub use snapshot::Snapshot;
pub use worktree::{Head, Worktree, git_dir};

/// The version of git, as `git --version` gives it after `git version `: `2.47.3`, or `2.54.0
/// (Apple Git-157)` for Apple's; `None` where git isn't installed or doesn't run, as a Mac's
/// `/usr/bin/git` doesn't without Apple's developer tools. git is run for it once for each git
/// installed: again only once the one found changed, and each time while none said one. This
/// machine's alone.
pub fn version() -> Option<String> {
    static SAID: Mutex<Option<(command::Installed, String)>> = Mutex::new(None);
    let installed = command::Installed::git()?;
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((known, version)) = said.as_ref()
        && *known == installed
    {
        return Some(version.clone());
    }
    let read = (Git::at(&Place::Here, Path::new("/")).ok()?.arg("--version")).read_optional()?;
    let version = read.strip_prefix("git version ")?.to_owned();
    *said = Some((installed, version.clone()));
    Some(version)
}

/// The remote the repository at `dir`, in `place`, goes by: `origin`, or the first there is;
/// `None` with no remote.
pub fn default_remote(place: &Place, dir: &Path) -> Option<String> {
    let remotes = Git::at(place, dir).ok()?.arg("remote").read_optional()?;
    let origin = remotes.lines().find(|remote| *remote == "origin");
    origin.or_else(|| remotes.lines().next()).map(str::to_owned)
}

/// Where the remote the repository at `dir`, in `place`, goes by fetches from: `origin`'s URL,
/// or else the first remote's in `git remote`'s order, by name; `None` with no remote, or none
/// with a URL. The URL is the one git fetches from, its `url.<base>.insteadOf` rules applied, as
/// `git remote get-url` gives it: every remote's read in one `git remote -v`. An error when `dir`
/// is in no repository.
pub fn remote_url(place: &Place, dir: &Path) -> Result<Option<String>> {
    let listed = Git::at(place, dir)?.args(["remote", "-v"]).read()?;
    let remotes: Vec<(&str, &str)> =
        (listed.lines()).filter_map(|line| line.split_once('\t')).collect();
    let chosen = (remotes.iter().find(|&&(name, _)| name == "origin")).or(remotes.first());
    let Some(&(chosen, _)) = chosen else {
        return Ok(None);
    };
    let url = (remotes.iter())
        .filter(|&&(name, _)| name == chosen)
        .find_map(|(_, said)| said.strip_suffix(" (fetch)"));
    Ok(url.map(str::to_owned))
}

/// The name of the repository whose main checkout, or bare repository, is `path`, read from the
/// path alone: its folder's name, less a bare repository's `.git`.
pub fn repo_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    name.strip_suffix(".git").unwrap_or(&name).to_owned()
}

/// A repository, reached through its main checkout, where it is.
#[derive(Clone, Debug)]
pub struct Repo {
    place: Place,
    path: PathBuf,
}

impl Repo {
    /// The repository `path`, in `place`, belongs to, from its main checkout, a linked worktree,
    /// or any folder inside one.
    pub fn open(place: &Place, path: &Path) -> Result<Repo> {
        Repo::open_listing(place, path).map(|(repo, _)| repo)
    }

    /// The repository `path`, in `place`, belongs to, as [`Repo::open`] finds it, and its
    /// checkouts, as [`Repo::worktrees`] lists them, from one listing.
    pub fn open_listing(place: &Place, path: &Path) -> Result<(Repo, Vec<Worktree>)> {
        let list = Git::at(place, path)?
            .args(["worktree", "list", "--porcelain", "-z"])
            .read()
            .map_err(|error| {
                if error.message.contains("not a git repository") {
                    GitError::refused(format!("{} is not in a git repository.", path.display()))
                } else {
                    error
                }
            })?;
        let main = command::nul_fields(&list)
            .next()
            .and_then(|field| field.strip_prefix("worktree "))
            .ok_or_else(|| GitError::refused("Git listed no checkouts."))?;
        let repo = Repo {
            place: place.clone(),
            path: PathBuf::from(main),
        };
        Ok((repo, worktree::parse_list(&list)))
    }

    /// Where the repository and its checkouts are.
    pub fn place(&self) -> &Place {
        &self.place
    }

    /// The main checkout, or the repository itself when it is bare.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Git in the repository; an error where no git is installed ([`Git::at`]).
    fn git(&self) -> Result<Git> {
        Git::at(&self.place, &self.path)
    }

    /// The repository's name (`repo_name`).
    pub fn name(&self) -> String {
        repo_name(&self.path)
    }

    /// Where the repository's remote fetches from (`remote_url`).
    pub fn remote_url(&self) -> Result<Option<String>> {
        remote_url(&self.place, &self.path)
    }

    /// Every checkout but those whose folder is gone.
    pub fn worktrees(&self) -> Result<Vec<Worktree>> {
        let output = (self.git()?)
            .args(["worktree", "list", "--porcelain", "-z"])
            .read()?;
        Ok(worktree::parse_list(&output))
    }

    /// The folders whose changes can change what `worktrees` lists: the repository's own git
    /// folder, with the main checkout's `HEAD`, its `worktrees` folder when it has one, and the
    /// folder there of each linked worktree, with that worktree's `HEAD` and where it is. Folders
    /// of this machine's, which its watcher follows.
    pub fn metadata_dirs(&self) -> Result<Vec<PathBuf>> {
        let common = (self.git()?)
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .read()?;
        let common = real_path(&self.place, Path::new(common.trim_end_matches('\n')));
        let linked = common.join("worktrees");
        let mut dirs = vec![common];
        let Ok(entries) = std::fs::read_dir(&linked) else {
            return Ok(dirs);
        };
        let mut each: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_dir())
            .collect();
        each.sort();
        dirs.push(linked);
        dirs.extend(each);
        Ok(dirs)
    }

    /// Local and remote-tracking branches, most recently committed to first.
    pub fn branches(&self) -> Result<Vec<Ref>> {
        let output = (self.git()?)
            .args([
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes",
            ])
            .read()?;
        Ok(refs::parse_refs(&output))
    }

    /// The branch among `branches` that new worktrees start from unless the user picks
    /// another.
    pub fn default_base(&self, branches: &[Ref]) -> Option<Ref> {
        let origin_head = (self.git().ok()?)
            .args(["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"])
            .read_optional();
        refs::default_base(origin_head.as_deref(), branches)
    }

    /// Who commits in the repository: the author's name and address git would write on a commit
    /// made there now ([`Signature::of`]); none when git can't say who.
    pub fn identity(&self) -> Option<(String, String)> {
        signature::author(&self.place, &self.path).ok()
    }

    /// Has the repository commit as `name` and `email`, in its own config.
    pub fn set_identity(&self, name: &str, email: &str) -> Result<()> {
        (self.git()?).args(["config", "user.name", name]).run()?;
        (self.git()?).args(["config", "user.email", email]).run()
    }

    /// The value git's config has for `key`, if any.
    fn config(&self, key: &str) -> Option<String> {
        (self.git().ok()?)
            .args(["config", "--get", key])
            .read_optional()
    }

    /// The commit `branch` points at here; `None` when it isn't here.
    pub fn tip(&self, branch: &Ref) -> Result<Option<String>> {
        let tip = (self.git()?)
            .args(["rev-parse", "--verify", "--quiet"])
            .arg(branch.full())
            .find()?;
        Ok(tip.map(|tip| tip.trim().to_owned()))
    }

    /// Whether `commit` is here and `tip` is it or comes after it: a branch at `commit`
    /// somewhere else has no commits `tip` lacks.
    pub fn contains(&self, tip: &str, commit: &str) -> Result<bool> {
        (self.git()?)
            .args(["merge-base", "--is-ancestor", commit, tip])
            .succeeds()
    }

    /// Whether git lists a checkout at `path`.
    pub(crate) fn lists(&self, path: &Path) -> Result<bool> {
        let path = real_path(&self.place, path);
        let listed = self.worktrees()?;
        Ok(listed
            .iter()
            .any(|worktree| real_path(&self.place, &worktree.path) == path))
    }
}
