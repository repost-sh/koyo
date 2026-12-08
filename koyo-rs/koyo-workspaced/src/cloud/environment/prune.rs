//! Deleting the environments no worktree was made from in 30 days (`docs/cloud.md` 3.5): run
//! when Cloud on the server turns ready and after each making, so nothing grows while nothing is
//! made. One being made or copied from, whose lock is held, stays.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use koyo_incus::Client;

use super::{Environments, USED};
use crate::cloud::run;

/// How long an environment no worktree was made from is kept.
pub const KEPT: Duration = Duration::from_hours(30 * 24);

/// Deletes the environments of `client`'s project, `koyo-environments`, that no worktree was
/// made from since `KEPT` before `now`: the names of those deleted.
pub fn prune(client: &Client, environments: &Environments, now: SystemTime) -> Vec<String> {
    let instances = match client.instances() {
        Ok(instances) => instances,
        Err(error) => {
            log::warn!("couldn't list the environments to prune: {error}");
            return Vec::new();
        }
    };
    let now = now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let mut deleted = Vec::new();
    for instance in instances {
        let Some(used) = (instance.config.get(USED)).and_then(|used| used.parse::<u64>().ok())
        else {
            continue;
        };
        if now.saturating_sub(used) <= KEPT.as_secs() {
            continue;
        }
        let lock = environments.lock(&instance.name);
        let Some(_held) = lock.try_lock() else {
            continue;
        };
        match run::remove(client, &instance.name) {
            Ok(()) => deleted.push(instance.name),
            Err(error) => log::warn!("couldn't delete the environment {}: {error}", instance.name),
        }
    }
    deleted
}
