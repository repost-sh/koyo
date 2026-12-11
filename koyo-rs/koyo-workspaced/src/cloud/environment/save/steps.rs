//! A save's steps as it plans and times them (`docs/cloud.md` 6.3): those it takes after its
//! container's, as its `.koyo/koyo.yml` names them; each step as the project's last times say it
//! takes, and the steps after it (`store::timings`), from which what's left of a save is reckoned.

use std::path::Path;

use koyo_workspace_control::{Pace, SaveStep};

use super::Saving;
use crate::cloud::environment::yml::KoyoYml;
use crate::cloud::pace;
use crate::cloud::worktrees::start::Script;
use crate::store::{Store, Timed};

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
    pace::pace(store, project, (timed(step), &after), since, None)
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

/// The steps a save takes after its container's, as `yml`, its `.koyo/koyo.yml`, names them:
/// `install`, the services and `start`, then the branch.
pub(super) fn plan(yml: &KoyoYml) -> Vec<SaveStep> {
    let scripts = [
        (Script::Install, SaveStep::Install),
        (Script::Services, SaveStep::Services),
        (Script::Start, SaveStep::Start),
    ];
    let named = scripts.into_iter().filter(|(script, _)| script.named(yml));
    [SaveStep::Container]
        .into_iter()
        .chain(named.map(|(_, step)| step))
        .chain([SaveStep::Branch])
        .collect()
}
