//! A project's environment as an agent sets it up (`docs/cloud.md` 4.2): the setup under way,
//! the `.koyo/` the setup's checkout has, as the Environment panel follows it, and its save, from
//! scratch, onto the branch [`ENVIRONMENT_BRANCH`]. The wire carries the state and the step; each
//! client words them (`crate::words`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::container::ProjectPart;
use crate::model::WorktreeId;
use crate::pace::Pace;

/// The branch a project's environment is set up and saved on, on the server and on this Mac.
pub const ENVIRONMENT_BRANCH: &str = "koyo/environment";

/// What a followed checkout's `.koyo/` holds, and its save, as each [`FollowedEnvironment`]
/// says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    pub written: Written,
    pub save: Save,
}

/// A checkout's `.koyo/` as it stands, and what it makes of the project, in the order the
/// Environment panel shows it, each part read as soon as it's there: what the project itself
/// says from the first, what the agent writes as it writes it. While the checkout's container is
/// made, nothing is there yet ([`Written::default`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    /// The id of `.koyo/`'s tree, as it would be committed, once there's a `.koyo/koyo.yml`;
    /// none before, when there's nothing to save.
    pub tree: Option<String>,
    /// What Nix gives the project.
    pub nix: Nix,
    /// The package managers the project installs its dependencies with, each by a lockfile of
    /// the checkout's.
    pub dependencies: Part<Vec<Dependency>>,
    /// The services of the compose files `.koyo/koyo.yml` names, as `docker compose config`
    /// resolves them, once it reads; until then, those of the project's own compose file at the
    /// checkout's root, by Compose's default names.
    pub services: Part<Vec<ComposeService>>,
    /// Its `.koyo/koyo.yml`.
    pub yml: Part<KoyoYml>,
}

/// What the flake in `.koyo/` gives the project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nix {
    /// The nixpkgs release branch its `.koyo/flake.lock` pins.
    pub nixpkgs: Part<String>,
    /// The packages its dev shell takes.
    pub packages: Part<Vec<Package>>,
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

/// The scripts `.koyo/koyo.yml` runs, either of which may be missing, and the processes Koyo
/// runs, each in a terminal of its own named after it: each one's command, by its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KoyoYml {
    pub install: Option<String>,
    pub start: Option<String>,
    pub processes: BTreeMap<String, String>,
}

/// A service a compose file runs: its name, the image it runs, unless it's built, and the ports
/// it publishes, each as Compose says it, `5432`, or with its protocol when that isn't TCP.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeService {
    pub name: String,
    pub image: Option<String>,
    pub ports: Vec<String>,
}

/// A part of what's written, read; not written yet, as a file the agent hasn't written; there
/// and still being read, as the packages of a flake while nix evaluates it; or why it couldn't
/// be read, as a file that doesn't parse.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Part<T> {
    Read(T),
    #[default]
    Unwritten,
    Reading,
    Unread { why: String },
}

/// Where the environment's save stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Save {
    /// What's written isn't what was saved last, or nothing was.
    Unsaved,
    /// Being saved: the steps it took, `done`, in order, then the one it's at, `step`, going as
    /// `pace` says. A step it needn't take, as an environment the server has already, is never
    /// said.
    Saving {
        done: Vec<SaveStep>,
        step: SaveStep,
        pace: Pace,
    },
    /// What's written is what was saved last, on [`ENVIRONMENT_BRANCH`].
    Saved,
    /// After the steps it took, `done`, `step` failed, as `failure` says: nothing was committed.
    Failed {
        done: Vec<SaveStep>,
        step: SaveStep,
        failure: SaveFailure,
    },
}

/// What failed in a save: Koyo's own work, which the agent can't mend, or the project's, what its
/// `.koyo/` says to run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "camelCase")]
pub enum SaveFailure {
    /// Koyo's own work: a container made or started, `.koyo/` committed, a commit fetched, a
    /// branch saved. Why, in a line.
    Koyo { why: String },
    /// What the checkout's `.koyo/` says to run: its Nix, `install`, its services or `start`.
    /// Which part, `part`, whichever step ran it, and how it ended, as `detail` says, after
    /// printing `output`, its last part, which may be nothing.
    Project {
        part: ProjectPart,
        detail: String,
        output: String,
    },
}

/// A step of a save, each said in the panel on a line of its own (6.3), and only when the save
/// takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveStep {
    /// When the server has no environment for the checkout's `.koyo/`, the save's first step:
    /// `.koyo/` committed, and the project's environment built from it, its Nix fetched and its
    /// `install` run once.
    Environment,
    /// When the server has that environment, the save's first step, `.koyo/` committed and the
    /// environment found; either way a container copied from the environment and started, the
    /// checkout made in it, and the project's environment made there.
    Container,
    /// `install` running there, when `.koyo/koyo.yml` has one.
    Install,
    /// The services of the compose files `.koyo/koyo.yml` names brought up there, when it names
    /// any.
    Services,
    /// `start` running there, when `.koyo/koyo.yml` has one.
    Start,
    /// `.koyo/` committed on [`ENVIRONMENT_BRANCH`], kept by the server and taken by this Mac.
    Branch,
}

/// A setup of a project's environment under way, in its worktree on [`ENVIRONMENT_BRANCH`]:
/// the worktree's container being made, then the agent setting the environment up at work there.
/// No call carries it: each client knows it from the worktree's container and the setup's chat,
/// and words it (`crate::words`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// The worktree's container being made, at whichever step.
    Container,
    /// The agent at work.
    Agent,
}

/// A followed environment changed: the worktree `worktree` of `project` has this now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowedEnvironment {
    pub project: PathBuf,
    pub worktree: WorktreeId,
    pub environment: Environment,
}
