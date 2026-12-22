//! New Worktree on a project of a host's, as the Mac's dialog offers it (`docs/cloud.md` 6.2):
//! what new worktrees of the project start from and the folder its host makes them in
//! ([`branches`]); where it's made, on the project's host or in Cloud, on one of the pool's Linux
//! servers in a container of its own, each server with why it can't take one ([`servers`]), which
//! takes along the files git ignores that are ticked ([`offered_files`]); and making it
//! ([`create`]). The choices and sentences are the Mac's own (`koyo_workspace_api::new_worktree`).
//! Made, the worktree comes in the pool's list as its host's follow hears it, and in Cloud each
//! step of its container's making with it, as every change to a followed host's worktrees does
//! (`lists`).
//!
//! In Cloud a worktree is made only from a base whose tip has a `.koyo/` environment, which the
//! host refuses in the Mac's words when it has none: the Mac has an agent set one up first (Set
//! Up Environment), which the phone doesn't, and offers the branch one was saved on in its place,
//! as the phone does.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_pool_api::{DeviceId, Name};
use koyo_workspace_api::new_worktree::{
    self, Preview, environment_branch, environment_offered, no_environment, ticked_at_first,
    unready,
};
use koyo_workspace_api::words::{Named, Naming};
use koyo_workspace_api::{self as workspace, Facts, Key, Prefix, Reason, Ref, Start};
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::follows::{self, Followed};
use crate::home::Part;
use crate::projects::Worktree;
use crate::shared::Shared;

/// What new worktrees of a project start from, and where its host makes them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bases {
    /// What new branches go under, if anything: a new one is `<prefix>/<name>`.
    pub prefix: Option<String>,
    /// The branches to start from, or to work on, most recently committed to first.
    pub branches: Vec<Base>,
    /// The one new work starts from unless another is picked.
    pub default: Option<Ref>,
    /// The folder the host makes the project's worktrees in.
    pub folder: PathBuf,
    /// The branch an environment was saved on, when the project has it with one: what Cloud
    /// offers to start from in place of a base with none.
    pub environment: Option<Offered>,
}

/// A branch to start from, or to work on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Base {
    pub branch: Ref,
    /// Why Cloud makes no worktree from it, its tip having no `.koyo/` environment: "main has no
    /// .koyo/ environment. An agent can set one up." None when it has one.
    pub no_environment: Option<String>,
}

/// The branch an environment was saved on, which Cloud offers to start from: **Base on
/// koyo/environment**, and what's said beside it, "koyo/environment has one."
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    pub branch: Ref,
    pub said: String,
}

/// One of the pool's Linux servers, which Cloud makes a worktree on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub key: DeviceId,
    pub name: Name,
    /// Why it can't take a worktree now, in the Mac's words: "Offline", "git isn't installed on
    /// buildbox.", "Preparing for Cloud", "Not ready for Cloud: ...". None when it can.
    pub why: Option<String>,
}

/// A file git ignores in the project's main checkout, which a worktree made in Cloud takes
/// along when it's ticked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedFile {
    /// Its path in the checkout.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// Whether it's ticked at first: every one but those with `prod` in their name.
    pub ticked: bool,
}

/// Where a new worktree is made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum On {
    /// On the project's host.
    Host,
    /// In Cloud, on `server`, in a container of its own, taking `files` along, the paths of the
    /// offered files ticked; none when `server` is the project's host, which has them.
    Cloud { server: DeviceId, files: Vec<String> },
}

/// A new worktree, as New Worktree asks for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewWorktree {
    /// The host of the project's main checkout, which the branches were read on.
    pub host: DeviceId,
    /// The project's main checkout there.
    pub project: PathBuf,
    /// What the project is known by, and what it's called, as the pool's list says.
    pub key: Key,
    pub project_name: String,
    /// What it's for, which names its folder and a new branch.
    pub name: String,
    /// What it checks out: a new branch from a base under what [`Bases::prefix`] said, or a
    /// branch itself.
    pub start: Start,
    pub on: On,
}

/// What new worktrees of `project`, the main checkout on `host`, start from, its branches named
/// under `prefix` as the person set it, and the folder `host` makes them in.
pub fn branches(
    shared: &Arc<Shared>,
    host: DeviceId,
    project: &Path,
    prefix: Prefix,
) -> Result<Bases, PhoneError> {
    let client = shared.workspace(host)?;
    Ok(said_of(shared.answer(host, client.branches(project, prefix))?))
}

/// What the host said `bases` are as New Worktree says them: each branch with why Cloud makes
/// none from it, and the branch an environment was saved on offered.
fn said_of(bases: workspace::Bases) -> Bases {
    let environments = bases.environments;
    let base = |branch: Ref| Base {
        no_environment: (!environments.contains(&branch)).then(|| no_environment(&branch)),
        branch,
    };
    let branches = bases.branches.into_iter().map(base).collect();
    let environment = environment_branch(&environments).map(|branch| Offered {
        said: environment_offered(branch),
        branch: branch.clone(),
    });
    Bases {
        prefix: bases.prefix,
        branches,
        default: bases.default,
        folder: bases.folder,
        environment,
    }
}

/// The pool's Linux servers, which Cloud makes a worktree on, by name, each with why it can't
/// take one, as its facts say: offline, without git, or Cloud there not ready. Which of it and
/// `host`, the project's, is behind the other the phone can't tell: making the worktree there
/// says so.
pub fn servers(shared: &Arc<Shared>, host: DeviceId) -> Vec<Server> {
    let from = shared.named(&host);
    let mut listed = shared.servers();
    listed.sort_by(|one, other| one.1.as_str().cmp(other.1.as_str()));
    std::thread::scope(|scope| {
        let asking: Vec<_> = (listed.into_iter())
            .map(|(key, name)| {
                let naming = Naming {
                    branch: String::new(),
                    from: from.clone(),
                    to: Named::as_is(name.as_str()),
                    to_device: Some(key),
                };
                scope.spawn(move || {
                    let why = why(shared, key, &naming);
                    Server { key, name, why }
                })
            })
            .collect();
        (asking.into_iter())
            .filter_map(|asked| asked.join().ok())
            .collect()
    })
}

/// Why the server `server` can't take a worktree now, worded with `naming`.
fn why(shared: &Arc<Shared>, server: DeviceId, naming: &Naming) -> Option<String> {
    if !shared.reachable(&server) {
        return why_of(None, naming);
    }
    let facts = shared.workspace(server).and_then(|client| shared.answer(server, client.facts()));
    why_of(facts.ok().as_ref(), naming)
}

/// Why a server whose facts are `facts`, none when it couldn't be reached, can't take a worktree
/// now, worded with `naming`: offline, without git, or Cloud there not ready.
fn why_of(facts: Option<&Facts>, naming: &Naming) -> Option<String> {
    match facts {
        None => Some(Reason::Offline.sentence(naming)),
        Some(facts) if facts.git.is_none() => Some(Reason::NoGit.sentence(naming)),
        Some(facts) => unready(&facts.cloud.readiness),
    }
}

/// The files git ignores in `project`, the main checkout on `host`, which a worktree made in
/// Cloud takes along when they're ticked: each ticked at first but those with `prod` in their
/// name.
pub fn offered_files(
    shared: &Arc<Shared>,
    host: DeviceId,
    project: &Path,
) -> Result<Vec<OfferedFile>, PhoneError> {
    let client = shared.workspace(host)?;
    let offered = shared.answer(host, client.offered_files(project))?;
    Ok(ticked(offered))
}

/// The files `offered`, each ticked at first or not.
fn ticked(offered: workspace::Offered) -> Vec<OfferedFile> {
    (offered.files.into_iter())
        .map(|file| OfferedFile {
            ticked: ticked_at_first(&file.path),
            path: file.path,
            size: file.size,
        })
        .collect()
}

/// Makes the worktree `new` asks for: on the project's host, or in Cloud on a server, which the
/// project's host sends the base's commits first with the files ticked, and whose projects are
/// followed from then on, unless they are already, as the Mac's window follows every host's. The
/// pool's list shows it as the host's follow hears it.
pub fn create(shared: &Arc<Shared>, new: NewWorktree) -> Result<Worktree, PhoneError> {
    let (server, files) = match new.on {
        On::Cloud { server, files } if server != new.host => (server, files),
        On::Cloud { .. } | On::Host => {
            let client = shared.workspace(new.host)?;
            let made = client.create_worktree(&new.project, &new.name, new.start);
            let made = shared.answer(new.host, made)?;
            return Ok(Worktree::of(new.host, made, &new.project_name));
        }
    };
    let there = shared.workspace(server)?;
    let made = there.create_worktree_from(&new.key, &new.name, new.start, new.host, files);
    let created = shared.answer(server, made)?;
    let projects = Followed::Part(server, Part::Projects);
    if !shared.follows.follows(&projects) {
        follows::answered(shared, &follows::ask(shared, &projects)?)?;
    }
    Ok(Worktree::of(server, created.worktree, &created.project.name))
}

/// What New Worktree says a worktree called `name` that checks out as `start` is made as, under
/// its name: the branch it checks out, and its folder in `folder`, where the project's host makes
/// it (`Bases::folder`), none in Cloud. None while `name` names nothing for a new branch.
pub fn preview(name: &str, start: &Start, folder: Option<&Path>) -> Option<Preview> {
    new_worktree::preview(name, start, folder)
}

#[cfg(test)]
mod tests;
