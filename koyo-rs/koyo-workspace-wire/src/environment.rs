//! A project's environment as an agent sets it up (`docs/cloud.md` 4.2): the `.koyo/` the
//! setup's checkout has, as the Environment panel follows it, and its save, from scratch, onto the
//! branch [`ENVIRONMENT_BRANCH`]. The wire carries the state and the step; each client words them
//! (`crate::words`).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::WorktreeId;

/// The branch a project's environment is set up and saved on, on the server and on this Mac.
pub const ENVIRONMENT_BRANCH: &str = "koyo/environment";

/// `environment.follow`'s answer: what the checkout's `.koyo/` holds now, and its save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    /// What's written, once there's a `.koyo/koyo.yml`; none before.
    pub written: Option<Written>,
    pub save: Save,
}

/// A checkout's `.koyo/` as it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    /// The id of its tree, as it would be committed.
    pub tree: String,
    /// Its `.koyo/koyo.yml`'s scripts.
    pub scripts: Read<KoyoScripts>,
    /// The names of the packages its flake's dev shell takes.
    pub packages: Read<Vec<String>>,
}

/// How a project is installed and started, as `.koyo/koyo.yml` says: either may be missing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KoyoScripts {
    pub install: Option<String>,
    pub start: Option<String>,
}

/// A part of what's written, read; or why it couldn't be, as a file that doesn't parse.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Read<T> {
    Read(T),
    Unread { why: String },
}

/// Where the environment's save stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Save {
    /// What's written isn't what was saved last, or nothing was.
    Unsaved,
    /// Being saved: the steps it took, `done`, in order, then the one it's at, `step`. A step it
    /// needn't take, as an environment the server has already, is never said.
    Saving { done: Vec<SaveStep>, step: SaveStep },
    /// What's written is what was saved last, on [`ENVIRONMENT_BRANCH`].
    Saved,
    /// After the steps it took, `done`, `step` failed, as `detail` says, after printing
    /// `output`, its last part: nothing was committed.
    Failed {
        done: Vec<SaveStep>,
        step: SaveStep,
        detail: String,
        output: String,
    },
}

/// A step of a save worth saying in the panel (6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveStep {
    /// The project's environment made from the checkout's `.koyo/`, from scratch, its install
    /// run first, when the server has none for it.
    Environment,
    /// `.koyo/` committed and the project's environment for it found; then a container copied
    /// from it and started, the checkout made in it, and the project's environment made there.
    Container,
    /// `install` running there.
    Install,
    /// `start` running there.
    Start,
    /// `.koyo/` committed on [`ENVIRONMENT_BRANCH`], kept by the server and taken by this Mac.
    Branch,
}

/// A followed environment changed: the worktree `worktree` of `project` has this now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowedEnvironment {
    pub project: PathBuf,
    pub worktree: WorktreeId,
    pub environment: Environment,
}
