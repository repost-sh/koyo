//! The worktrees in containers being made on the host (`makings.json`, `docs/cloud.md` 3.5), each
//! from the moment it's asked for until its container runs: what it was asked to be, the step it
//! is at, and, once one failed, why. Each is written before its step is taken, so a making cut
//! short says how far it got, and **Try Again** takes it from there.

use std::io;
use std::path::PathBuf;

use koyo_gateway_control::kept;
use koyo_workspace_control::{ContainerStep, FetchId, Identity, Key, Start, WorktreeId};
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
    /// Why that step failed; none while it's under way.
    pub failed: Option<String>,
}

/// A step of a making, in order (`docs/cloud.md` 3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// The project's environment for its `.koyo/`, found or made.
    Environment,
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
    /// `install` run.
    Install,
    /// `start` run.
    Start,
}

impl Stage {
    /// The steps, in order.
    pub const ALL: [Stage; 9] = [
        Stage::Environment,
        Stage::Copy,
        Stage::Boot,
        Stage::Checkout,
        Stage::Carried,
        Stage::Files,
        Stage::Develop,
        Stage::Install,
        Stage::Start,
    ];

    /// The step the worktree's row says it's at.
    pub fn said(self) -> ContainerStep {
        match self {
            Stage::Environment => ContainerStep::Environment,
            Stage::Copy
            | Stage::Boot
            | Stage::Checkout
            | Stage::Carried
            | Stage::Files
            | Stage::Develop => ContainerStep::Container,
            Stage::Install => ContainerStep::Install,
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
