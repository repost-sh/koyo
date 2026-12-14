//! New Worktree's choices and sentences, as the Mac's dialog and the phone both offer it
//! (`docs/cloud.md` 6.2): the folder the project's host makes its worktrees in, and the branch and
//! folder a name makes there, as the host names them (`koyo_worktree_names`); under Cloud, why a
//! server can't take one as Cloud there stands, the files git ignores that it takes along, each
//! ticked at first but those with `prod` in their name (C7), and what a base with no `.koyo/`
//! environment says, which Cloud makes none from (C6), with the branch an environment was saved
//! on offered in its place ([`ENVIRONMENT_BRANCH`]).

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cloud::Readiness;
use crate::environment::ENVIRONMENT_BRANCH;
use crate::model::Start;

/// What a new worktree is made as, said under its name before it's made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    /// The branch it checks out: a new one may yet get a number, if its name is taken.
    pub branch: String,
    /// Its folder, where the host's folder is known: none in Cloud, where the server names its
    /// container's.
    pub folder: Option<PathBuf>,
}

/// What a worktree called `name`, which checks out as `start` says, is made as: the branch, and
/// its folder in `folder` when that's known. None while `name` names nothing for a new branch.
pub fn preview(name: &str, start: &Start, folder: Option<&Path>) -> Option<Preview> {
    let named = match start {
        Start::NewBranch { prefix, .. } => koyo_worktree_names::Start::NewBranch {
            prefix: prefix.as_deref(),
        },
        Start::Existing { branch } => koyo_worktree_names::Start::Existing {
            branch: branch.branch(),
        },
    };
    let slug = koyo_worktree_names::slug(name, named);
    let existing = matches!(start, Start::Existing { .. });
    (existing || !slug.is_empty()).then(|| Preview {
        branch: koyo_worktree_names::branch(name, named),
        folder: folder.map(|folder| folder.join(&slug)),
    })
}

/// The folder the host, whose new worktrees go in `worktrees_dir`, makes those of the project
/// whose main checkout is `project` in: one named after the project's.
pub fn folder(worktrees_dir: &Path, project: &Path) -> PathBuf {
    let name = project.file_name().unwrap_or_default();
    worktrees_dir.join(name)
}

/// Whether the offered file at `path`, which git ignores, starts ticked to go along: every one
/// but those with `prod` in their name, as `.env.production`.
pub fn ticked_at_first(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    !name.to_lowercase().contains("prod")
}

/// Why a server whose Cloud is `readiness` can't take a worktree now, if it can't: "Preparing for
/// Cloud", a status, with no "…", which in a menu reads as an item that opens a sheet; or "Not
/// ready for Cloud: its containers get no network."
pub fn unready(readiness: &Readiness) -> Option<String> {
    match readiness {
        Readiness::Ready => None,
        Readiness::Preparing { .. } => Some("Preparing for Cloud".to_owned()),
        Readiness::NotReady { reason, .. } => {
            Some(format!("Not ready for Cloud: {}", reason.why()))
        }
    }
}

/// What New Worktree says of the base `base` in Cloud when it has no environment, which Cloud
/// makes none from: "main has no .koyo/ environment. An agent can set one up."
pub fn no_environment(base: &impl fmt::Display) -> String {
    format!("{base} has no .koyo/ environment. An agent can set one up.")
}

/// The branch an environment was saved on, `koyo/environment`, among `environments`, the
/// branches whose tip has one: what New Worktree offers to base a worktree in Cloud on in place
/// of a base with none.
pub fn environment_branch<T: fmt::Display>(environments: &[T]) -> Option<&T> {
    (environments.iter()).find(|branch| branch.to_string() == ENVIRONMENT_BRANCH)
}

/// What New Worktree says of `branch`, the branch an environment was saved on, beside its offer
/// to base the worktree on it: "koyo/environment has one."
pub fn environment_offered(branch: &impl fmt::Display) -> String {
    format!("{branch} has one.")
}

#[cfg(test)]
mod tests;
