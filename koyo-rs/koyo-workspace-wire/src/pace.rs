//! How a step under way goes (`docs/cloud.md` 6.1, 6.3), as a worktree's container's making and
//! an environment's save say it: since when it's under way, as the server's clock says; how much
//! of it is done, as the tool at work counts it, where that tool says how much there is; and how
//! long it and the steps after it took the last times they ran, from which what's left is
//! reckoned. The wire carries these; each client counts the time and words it (`crate::words`).

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// How a step under way goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pace {
    /// When the step began, in seconds since 1970, as the server's clock says.
    pub since: u64,
    /// How much of the step is done, as the tool at work counts it: none while no tool at work
    /// says how much there is.
    pub count: Option<Count>,
    /// How long the step took, in seconds, as the last times it ran say: none before it ran.
    pub takes: Option<u64>,
    /// How long the steps taken after it took, in seconds, as the last times they ran say: none
    /// while one of them hasn't run.
    pub after: Option<u64>,
}

/// How much of a step is done, as its tool counts it: `done` of `of`, Nix's paths fetched and
/// built of all it said it would, or the bytes of its images' layers Compose has pulled of all it
/// will.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub done: u64,
    pub of: u64,
}

impl Pace {
    /// The time now, in seconds since 1970, as this machine's clock says: a step's start where the
    /// server says it, how long it's been under way where a client counts it.
    pub fn now() -> u64 {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        since.map_or(0, |since| since.as_secs())
    }
}
