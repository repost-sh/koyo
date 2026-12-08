//! A project's environments on a server (`docs/cloud.md` 3.5): for each `.koyo/` a worktree is
//! made from, a stopped container in the project `koyo-environments` holding the project's
//! repository, the flake's tools fetched and `install` run once in a checkout since removed, and
//! its snapshot, which each worktree's container is a copy of (`snapshot`). One is made at a time
//! for each `.koyo/`, so worktrees waiting on the same one share its making; each copy made of
//! one notes it used, and those no worktree was made from in 30 days are deleted (`prune`). How
//! the project is installed and started is its `.koyo/koyo.yml` (`yml`).

pub mod prune;
pub mod snapshot;
#[cfg(test)]
mod tests;
pub mod yml;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use koyo_git::Repo;
use koyo_incus::{Client, Config};
use koyo_place::Layout;
use parking_lot::Mutex;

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

/// The commit an environment is made from: in the server's repository of the project, under the
/// ref of the fetch `fetch`, at `tip`.
pub struct Base<'a> {
    pub repository: &'a Repo,
    pub fetch: &'a str,
    pub tip: &'a str,
}

/// The environment of `base` for the project called `project`, found, or made when there's none,
/// and noted used: its container's name. One is made at a time for each `.koyo/`.
pub fn ensure(
    environments: &Environments,
    server: &Server<'_>,
    base: &Base<'_>,
    project: &str,
) -> Result<String, String> {
    let environment = (base.repository.environment_at(base.tip))
        .map_err(|error| error.message)?
        .ok_or_else(|| format!("{} has no .koyo/koyo.yml.", base.tip))?;
    let name = snapshot::name(project, &environment.tree);
    let lock = environments.lock(&name);
    let _held = lock.lock();
    if !snapshot::exists(&server.client, &name)? {
        snapshot::make(server, base, &name)?;
    }
    used(&server.client, &name, SystemTime::now())?;
    Ok(name)
}

/// Notes the environment `name` used at `now`.
pub fn used(client: &Client, name: &str, now: SystemTime) -> Result<(), String> {
    let seconds = now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let config = Config::from([(USED.to_owned(), seconds.to_string())]);
    let (_, etag) = client.instance(name).map_err(|error| error.to_string())?;
    (client.update_instance_config(name, &etag, &config)).map_err(|error| error.to_string())
}
