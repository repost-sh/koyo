//! A worktree in a container on a server (`docs/cloud.md` 3.2, 3.5): how its container stands,
//! as `worktrees.list` says it of each such worktree, from the first step of its making on. The
//! wire carries the step, how it goes (`pace`) and what failed; each client words them
//! (`crate::words`).

use serde::{Deserialize, Serialize};

use crate::pace::Pace;

/// How a worktree's container stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ContainerState {
    /// Being made, or started, at `step`, going as `pace` says.
    Working { step: ContainerStep, pace: Pace },
    /// Made, and its `start` run.
    Running,
    /// `step` failed, as `detail` says; **Try Again** takes it from there.
    Failed { step: ContainerStep, detail: String },
}

/// A step of a container's making worth saying on its worktree's row (6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContainerStep {
    /// The project's environment for the worktree's `.koyo/`, made first when the server has
    /// none.
    Environment,
    /// The container copied from it and started, the checkout made in it, its `.env` files and
    /// Koyo's files written, and the project's environment made there.
    Container,
    /// `install` running.
    Install,
    /// The services of the compose files `.koyo/koyo.yml` names brought up.
    Services,
    /// `start` running.
    Start,
}
