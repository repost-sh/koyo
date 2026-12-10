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

/// A checkout's `.koyo/` as it stands, and what it makes of the project, in the order the
/// Environment panel shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    /// The id of its tree, as it would be committed.
    pub tree: String,
    /// What Nix gives the project.
    pub nix: Nix,
    /// The package managers the project installs its dependencies with, each by a lockfile of
    /// the checkout's.
    pub dependencies: Read<Vec<Dependency>>,
    /// Its `.koyo/koyo.yml`.
    pub yml: Read<KoyoYml>,
}

/// What the flake in `.koyo/` gives the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nix {
    /// The nixpkgs release branch its `.koyo/flake.lock` pins.
    pub nixpkgs: Read<String>,
    /// The packages its dev shell takes.
    pub packages: Read<Vec<Package>>,
}

/// A package of the dev shell's: its name, and its version where it has one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub version: Option<String>,
}

/// A package manager the project uses, as a lockfile it installs from says: its name, and the
/// lockfile's path in the checkout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dependency {
    pub manager: String,
    pub lockfile: String,
}

/// What `.koyo/koyo.yml` runs: the services of its `services` files, as `docker compose config`
/// resolves them, then its scripts; any may be missing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KoyoYml {
    pub services: Read<Vec<ComposeService>>,
    pub install: Option<String>,
    pub start: Option<String>,
}

/// A service a compose file runs: its name, the image it runs, unless it's built, and the ports
/// it publishes, each as Compose says it, `5432`, or with its protocol when that isn't TCP.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeService {
    pub name: String,
    pub image: Option<String>,
    pub ports: Vec<String>,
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
