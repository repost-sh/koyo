//! An update asked of a host (`koyo.pool.v1.PoolService.Update`): what a member of the pool asks
//! a host to update to, its own build, with each Linux processor's artifact of it
//! ([`Request`]), and what the host says as the update goes: each step it takes, then how it
//! ended ([`Step`], [`Outcome`]), as a message each ([`Heard`]).

use serde::{Deserialize, Serialize};

use crate::text::Build;

/// An update asked for: to `build`, the caller's; a Linux host fetching its processor's artifact
/// of it, a Mac reading its own release's feed; ending the terminals and the chats at work there
/// only when `end_terminals`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub build: Build,
    pub artifacts: Vec<Artifact>,
    pub end_terminals: bool,
}

/// The Linux artifact of the release for one processor, as the asking device's own release
/// says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    /// Its target, `aarch64-unknown-linux-gnu` or `x86_64-unknown-linux-gnu`.
    pub target: String,
    /// The `https://` address of the folder it is in.
    pub address: String,
    /// In lowercase hex.
    pub sha256: String,
    pub bytes: u64,
}

impl Request {
    /// The artifact for `target`, if the request carries one.
    pub fn artifact(&self, target: &str) -> Option<&Artifact> {
        self.artifacts
            .iter()
            .find(|artifact| artifact.target == target)
    }
}

/// What a host says of an update asked of it, message after message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The update took a step.
    Step(Step),
    /// How it ended, the last message, unless restarting the gateway ended the call first.
    Ended(Outcome),
}

/// A step of an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The release downloads: so much of what it weighs has come.
    Downloading { received: u64, of: u64 },
    /// It came whole, and is checked.
    Checking,
    /// It's taken out of what came.
    Unpacking,
    /// It's put in place of the version that runs.
    Installing,
    /// It's the version installed.
    Installed,
    /// A daemon restarts into it. The gateway is the last, and its restart ends the call.
    Restarting(Daemon),
}

/// A daemon an update restarts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Daemon {
    Terminals,
    Chats,
    Workspace,
    Gateway,
}

/// How an update ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The version asked for is the one installed, and its daemons run it.
    Updated,
    /// It ran already: nothing was done.
    Current,
    /// It would end these, and wasn't told it may: nothing was done.
    Held {
        terminals: Vec<Terminal>,
        chats: Vec<String>,
    },
    /// Why it couldn't, a sentence. What ran runs as it did.
    Failed(String),
}

/// A terminal whose process runs on the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    /// What it's called: the title its program set, else what it runs
    /// (`TerminalRecord::display_title`).
    pub title: String,
    /// Where its shell is, as it last said.
    pub folder: String,
}
