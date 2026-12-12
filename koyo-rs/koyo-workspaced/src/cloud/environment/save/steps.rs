//! A save's steps as it plans and times them (`docs/cloud.md` 6.3): the one it begins at, the
//! environment's making when the server has none for its `.koyo/`; those it takes after its
//! container's, as its `.koyo/koyo.yml` names them; each step as the project's last times say it
//! takes, and the steps after it (`store::timings`), from which what's left of a save is reckoned.

use std::path::Path;

use koyo_workspace_control::{Failure, Key, Pace, SaveStep};

use super::Saving;
use crate::cloud::environment::snapshot;
use crate::cloud::environment::yml::KoyoYml;
use crate::cloud::pace;
use crate::cloud::worktrees::start::Script;
use crate::service::Service;
use crate::store::{Store, Timed};
use crate::wire;

impl Service {
    /// The step a save of the `.koyo/` whose tree is `tree`, of the project at `project` known
    /// by `key`, begins at: the environment's making when the server has none for it, so the
    /// panel says that from the first, as a making's row does (`worktrees::make`), or its
    /// container's, which finding the environment is said as.
    pub(super) fn first_step(
        &self,
        (project, key): (&Path, &Key),
        tree: &str,
    ) -> Result<SaveStep, Failure> {
        let name = snapshot::name(&wire::name(project, key), tree);
        let made = self.has_environment(&name)?;
        Ok(if made { SaveStep::Container } else { SaveStep::Environment })
    }
}

impl Saving {
    /// How `step` goes from `since`, as the times `store` keeps say it and the steps after it
    /// take.
    pub(super) fn pace(&self, store: &Store, step: SaveStep, since: u64) -> Pace {
        pace_of(store, (&self.project, &self.plan), step, since)
    }
}

/// How `step` of a save of the project at `project`, whose steps after its container's are
/// `plan`, goes from `since`, as the times `store` keeps say it and the steps after it take: the
/// project's environment comes before the container's.
pub(super) fn pace_of(store: &Store, (project, plan): (&Path, &[SaveStep]), step: SaveStep, since: u64) -> Pace {
    let after = match step {
        SaveStep::Environment => plan,
        step => {
            let at = plan.iter().position(|planned| *planned == step);
            at.map_or(&[][..], |at| &plan[at + 1..])
        }
    };
    let after: Vec<Timed> = after.iter().copied().map(timed).collect();
    pace::pace(store, project, (timed(step), Some(&after)), since, None)
}

/// A save's step as it's timed: its container is its trial.
pub(super) fn timed(step: SaveStep) -> Timed {
    match step {
        SaveStep::Environment => Timed::Environment,
        SaveStep::Container => Timed::Trial,
        SaveStep::Install => Timed::Install,
        SaveStep::Services => Timed::Services,
        SaveStep::Start => Timed::Start,
        SaveStep::Branch => Timed::Branch,
    }
}

/// The steps a save takes after its container's, as `yml`, its `.koyo/koyo.yml`, names them
/// (`Script::planned`): `install`, the services and `start`, then the branch.
pub(super) fn plan(yml: &KoyoYml) -> Vec<SaveStep> {
    let named = Script::planned(yml).into_iter().map(|script| match script {
        Script::Install => SaveStep::Install,
        Script::Services => SaveStep::Services,
        Script::Start => SaveStep::Start,
    });
    [SaveStep::Container]
        .into_iter()
        .chain(named)
        .chain([SaveStep::Branch])
        .collect()
}
