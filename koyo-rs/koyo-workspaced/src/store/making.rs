//! The worktrees in containers being made on the host (`makings.json`, `docs/cloud.md` 3.5), each
//! from the moment it's asked for until its container runs: what it was asked to be, the step it
//! is at, and, once one failed, what failed: Koyo's own work, or a part of the project's. Each is
//! written before its step is taken, so a making cut short says how far it got, and **Try Again**
//! takes it from there.

use std::io;
use std::path::PathBuf;

use koyo_gateway_control::kept;
use koyo_workspace_control::{
    ContainerFailure, ContainerStep, FetchId, Identity, Key, Start, WorktreeId,
};
use serde::{Deserialize, Serialize};

use super::Store;

/// The file's whole content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakingsFile {
    #[serde(default)]
    pub makings: Vec<Making>,
}

/// A worktree in a container being made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Making {
    /// The worktree's id, minted as it was asked for, which its record gets.
    pub worktree: WorktreeId,
    /// The host's repository of its project, and the key the project is known by.
    pub project: PathBuf,
    pub key: Key,
    /// Its container's name, which its checkout's folder in the work folder has too (C11).
    pub name: String,
    /// What the person called it, and what it checks out.
    pub called: String,
    pub start: Start,
    /// The branch it checks out, which its listing says while it's made.
    pub branch: String,
    /// The fetch its base is kept under in the host's repository of the project, and the commit
    /// that base is.
    pub fetch: FetchId,
    pub tip: String,
    /// Whether ignored files came along, which wait in the making's own repository.
    pub files: bool,
    /// Who commits in it.
    pub identity: Option<Identity>,
    /// The name of the environment its container is copied from, once it's found or made.
    pub environment: Option<String>,
    /// The step under way, or the one that failed.
    pub stage: Stage,
    /// What failed in that step; none while it's under way.
    pub failed: Option<ContainerFailure>,
}

/// A step of a making, in order (`docs/cloud.md` 3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// The project's environment for its `.koyo/`, which the server had as the making began:
    /// found, or made when it went meanwhile (`Snapshot`).
    Environment,
    /// The project's environment made first, as the server had none: from the making's first
    /// moment, or from when it was found gone, while another making makes it or this one does.
    Snapshot,
    /// Its container copied from that environment, with its devices.
    Copy,
    /// The container started.
    Boot,
    /// The checkout made in the container's own repository, on its branch.
    Checkout,
    /// The ignored files that came along written into the checkout.
    Carried,
    /// Koyo's files written: the terminal's resources, the profile, git's identity.
    Files,
    /// The project's environment made from the checkout's `.koyo/`.
    Develop,
    /// `install` run, when its `.koyo/koyo.yml` names it.
    Install,
    /// Its services brought up, when its `.koyo/koyo.yml` names any.
    Services,
    /// `start` run, when its `.koyo/koyo.yml` names it.
    Start,
}

impl Stage {
    /// The step taken after this one by a making whose steps after its container's are `plan`,
    /// in order, as its `.koyo/koyo.yml` names them; none after the last. The copy follows the
    /// environment, found or made.
    pub fn next(self, plan: &[Stage]) -> Option<Stage> {
        match self {
            Stage::Environment | Stage::Snapshot => Some(Stage::Copy),
            Stage::Copy => Some(Stage::Boot),
            Stage::Boot => Some(Stage::Checkout),
            Stage::Checkout => Some(Stage::Carried),
            Stage::Carried => Some(Stage::Files),
            Stage::Files => Some(Stage::Develop),
            Stage::Develop | Stage::Install | Stage::Services | Stage::Start => {
                plan.iter().copied().find(|planned| *planned > self)
            }
        }
    }

    /// The step the worktree's row says it's at: the project's environment only while it's
    /// made, the container while it's merely found.
    pub fn said(self) -> ContainerStep {
        match self {
            Stage::Snapshot => ContainerStep::Environment,
            Stage::Environment
            | Stage::Copy
            | Stage::Boot
            | Stage::Checkout
            | Stage::Carried
            | Stage::Files
            | Stage::Develop => ContainerStep::Container,
            Stage::Install => ContainerStep::Install,
            Stage::Services => ContainerStep::Services,
            Stage::Start => ContainerStep::Start,
        }
    }
}

impl Store {
    /// The worktrees in containers being made.
    pub fn makings(&self) -> &[Making] {
        &self.makings.makings
    }

    /// Keeps `making`, in place of the one of the same worktree if there's one.
    pub fn keep_making(&mut self, making: Making) -> io::Result<()> {
        self.edit_makings(|file| {
            file.makings.retain(|kept| kept.worktree != making.worktree);
            file.makings.push(making);
        })
    }

    /// Lets go of the making of `worktree`: its container runs.
    pub fn made(&mut self, worktree: &WorktreeId) -> io::Result<()> {
        self.edit_makings(|file| file.makings.retain(|kept| kept.worktree != *worktree))
    }

    /// Changes the makings as `edit` does, written first.
    fn edit_makings(&mut self, edit: impl FnOnce(&mut MakingsFile)) -> io::Result<()> {
        let mut makings = self.makings.clone();
        edit(&mut makings);
        kept::save(&self.dir.makings(), &makings)?;
        self.makings = makings;
        Ok(())
    }
}
