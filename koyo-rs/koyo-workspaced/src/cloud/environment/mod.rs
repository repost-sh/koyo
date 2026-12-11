//! A project's environments on a server (`docs/cloud.md` 3.5): for each `.koyo/` a worktree is
//! made from, or a move into Cloud brings (3.6), a stopped container in the project
//! `koyo-environments` holding the project's repository, the flake's tools fetched and `install`
//! run once in a checkout since removed, and its snapshot, which each worktree's container is a
//! copy of (`snapshot`). A commit with no
//! `.koyo/koyo.yml` has the project's empty environment, named after git's empty tree (4.2),
//! which the worktree its environment is set up in is copied from. One is made at a time for
//! each `.koyo/`, so worktrees waiting on the same one share its making; each copy made of one
//! notes it used, and those no worktree was made from in 30 days are deleted (`prune`). How the
//! project is installed and started is its `.koyo/koyo.yml` (`yml`).
//!
//! As an agent sets the environment up in its worktree's checkout (4.2), what it has written in
//! `.koyo/` is read, in one exec of Koyo's own program in the container (`reader`, `written`),
//! and followed (`follow`), and **Save** makes the environment from it from scratch, tries it in
//! a container of its own (`trial`), and saves it on its branch (`save`).

pub mod follow;
pub mod prune;
pub mod reader;
pub mod save;
pub mod snapshot;
#[cfg(test)]
mod tests;
mod trial;
pub mod written;
pub mod yml;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use koyo_git::{GitError, Kept, Repo};
use koyo_incus::{Client, Config};
use koyo_place::Layout;
use koyo_workspace_control::Count;
use parking_lot::Mutex;

use crate::cloud::worktrees::start::ScriptFailed;

/// The key an environment's container keeps when a worktree's container was last copied from
/// it, in seconds since 1970.
pub const USED: &str = "user.koyo.used";

/// The environments being made or used on the server, each under a lock of its own, by its
/// container's name.
#[derive(Debug, Default)]
pub struct Environments {
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl Environments {
    /// The lock of the environment `name`.
    pub fn lock(&self, name: &str) -> Arc<Mutex<()>> {
        Arc::clone(self.locks.lock().entry(name.to_owned()).or_default())
    }
}

/// What making an environment reaches on the server: Incus, for the project
/// `koyo-environments`; how its containers are laid out; and the server's data folder.
pub struct Server<'a> {
    pub client: Client,
    pub layout: &'a Layout,
    pub data: &'a Path,
}

/// The commit an environment is made from: in the server's repository of the project, kept
/// there as `kept` says, at `tip`: a new worktree's base, or a move's work, `.koyo/` uncommitted
/// at its source and all.
pub struct Base<'a> {
    pub repository: &'a Repo,
    pub kept: Kept<'a>,
    pub tip: &'a str,
}

/// The environment of `base` for the project called `project`, found, or made when there's none,
/// and noted used: its container's name. One is made at a time for each `.koyo/`; a base with no
/// `.koyo/koyo.yml` has the project's empty one. `missing` is told once, as it's found missing:
/// before this waits for another making of it, or, when it went while this waited, before this
/// makes it; and `heard` what Nix counts as this makes it.
pub fn ensure(
    environments: &Environments,
    server: &Server<'_>,
    base: &Base<'_>,
    project: &str,
    (missing, heard): (&mut dyn FnMut(), &dyn Fn(Option<Count>)),
) -> Result<String, ScriptFailed> {
    let name = of(base.repository, base.tip, project).map_err(|error| error.message)?;
    let found = snapshot::exists(&server.client, &name)?;
    if !found {
        missing();
    }
    let lock = environments.lock(&name);
    let _held = lock.lock();
    if !snapshot::exists(&server.client, &name)? {
        if found {
            missing();
        }
        snapshot::make(server, base, &name, heard)?;
    }
    used(&server.client, &name, SystemTime::now())?;
    Ok(name)
}

/// The name of the environment of the commit `tip` in `repository` for the project called
/// `project`: its `.koyo/`'s, or the project's empty one for a commit with no `.koyo/koyo.yml`.
pub fn of(repository: &Repo, tip: &str, project: &str) -> Result<String, GitError> {
    let tree = match repository.environment_at(tip)? {
        Some(environment) => environment.tree,
        None => repository.empty_tree()?,
    };
    Ok(snapshot::name(project, &tree))
}

/// Notes the environment `name` used at `now`.
pub fn used(client: &Client, name: &str, now: SystemTime) -> Result<(), String> {
    let seconds = now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let config = Config::from([(USED.to_owned(), seconds.to_string())]);
    let (_, etag) = client.instance(name).map_err(|error| error.to_string())?;
    (client.update_instance_config(name, &etag, &config)).map_err(|error| error.to_string())
}
