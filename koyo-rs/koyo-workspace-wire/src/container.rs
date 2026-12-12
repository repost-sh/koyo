//! A worktree in a container on a server (`docs/cloud.md` 3.2, 3.5): how its container stands,
//! as `worktrees.list` says it of each such worktree, from the first step of its making on. The
//! wire carries the step, how it goes (`pace`) and what failed, Koyo's own work or a part of the
//! project's, which a step of a save fails by too (`environment`); each client words them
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
    /// `step` failed, as `failure` says; **Try Again** takes it from there.
    Failed {
        step: ContainerStep,
        failure: ContainerFailure,
    },
}

/// What failed in a container's making or start: Koyo's own work, or the project's, what its
/// `.koyo/` says to run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "camelCase")]
pub enum ContainerFailure {
    /// Koyo's own work: a container copied or started, a checkout made, a file written. Why.
    Koyo { why: String },
    /// The part of the project's that failed, `part`, whichever step ran it, and how it ended,
    /// as `detail` says.
    Project { part: ProjectPart, detail: String },
}

/// A part of the project's own, which its `.koyo/` says to run. A step isn't a part: the
/// environment's making runs the project's Nix and its `install`, as a container's does, so
/// what failed says which part it was, and a client words it from that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectPart {
    /// The dev shell of its flake, as `nix print-dev-env` makes it.
    Nix,
    /// `install`.
    Install,
    /// The services of the compose files it names, as `docker compose up` brings them up.
    Services,
    /// `start`.
    Start,
}

/// A step of a container's making worth saying on its worktree's row (6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContainerStep {
    /// The project's environment for the worktree's `.koyo/`, made first when the server has
    /// none: its Nix fetched and its `install` run once.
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
