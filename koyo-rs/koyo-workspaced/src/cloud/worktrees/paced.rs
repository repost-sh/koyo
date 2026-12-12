//! How the step each making under way is at goes (`docs/cloud.md` 6.1): since when, by this
//! server's clock, from the moment the making is first said or found at it; what the tool at work
//! counted of it, Nix as it makes the project's environment, Compose as it pulls the services'
//! images; and how long it and the steps after it take, as the project's last makings and saves
//! say (`store::timings`), the steps after it those the making planned (`make::plan`). A step's
//! time is noted as the making moves on from it; one that failed begins again when it's tried
//! again.

use std::collections::HashMap;

use koyo_workspace_control::{ContainerStep, Count, Pace, WorktreeId};
use parking_lot::Mutex;

use crate::cloud::pace;
use crate::service::Service;
use crate::store::{Making, Stage, Timed};

/// The step each making under way is at, and the steps each making carried out planned after its
/// container's, by its worktree.
#[derive(Debug, Default)]
pub struct Paces {
    under: Mutex<HashMap<WorktreeId, Under>>,
    plans: Mutex<HashMap<WorktreeId, Vec<Stage>>>,
}

/// A making's step under way: which, since when, and what the tool at work counted of it.
#[derive(Clone, Copy, Debug)]
struct Under {
    step: ContainerStep,
    since: u64,
    count: Option<Count>,
}

impl Paces {
    /// The making of `worktree` at `step`: begun now unless it was at it.
    fn at(&self, worktree: &WorktreeId, step: ContainerStep) -> Under {
        let mut under = self.under.lock();
        let at = under.entry(worktree.clone()).or_insert(Under {
            step,
            since: Pace::now(),
            count: None,
        });
        if at.step != step {
            *at = Under {
                step,
                since: Pace::now(),
                count: None,
            };
        }
        *at
    }

    /// Notes that the tool at work counted `count` of the making of `worktree` at `step`.
    fn counted(&self, worktree: &WorktreeId, step: ContainerStep, count: Option<Count>) {
        self.at(worktree, step);
        if let Some(at) = self.under.lock().get_mut(worktree) {
            at.count = count;
        }
    }

    /// Notes that the making of `worktree`, carried out now, takes the steps `plan` after its
    /// container's.
    pub(super) fn planned(&self, worktree: &WorktreeId, plan: Vec<Stage>) {
        self.plans.lock().insert(worktree.clone(), plan);
    }

    /// Lets go of the making of `worktree`'s step and plan: it's made, or its step failed.
    pub(super) fn forget(&self, worktree: &WorktreeId) {
        self.under.lock().remove(worktree);
        self.plans.lock().remove(worktree);
    }
}

/// A making's step as it's timed.
fn timed(step: ContainerStep) -> Timed {
    match step {
        ContainerStep::Environment => Timed::Environment,
        ContainerStep::Container => Timed::Container,
        ContainerStep::Install => Timed::Install,
        ContainerStep::Services => Timed::Services,
        ContainerStep::Start => Timed::Start,
    }
}

/// The steps a making at `stage` takes after the one it says it's at, its steps after its
/// container's `plan`, as they're timed.
fn after(stage: Stage, plan: &[Stage]) -> Vec<Timed> {
    let at = stage.said();
    let mut after: Vec<ContainerStep> = Vec::new();
    let mut next = stage.next(plan);
    while let Some(stage) = next {
        let step = stage.said();
        if step != at && after.last() != Some(&step) {
            after.push(step);
        }
        next = stage.next(plan);
    }
    after.into_iter().map(timed).collect()
}

impl Service {
    /// How `making`'s step under way goes: what's left after it reckoned once it's carried out,
    /// which plans its steps.
    pub(crate) fn making_pace(&self, making: &Making) -> Pace {
        let step = making.stage.said();
        let paces = &self.cloud.makings.paces;
        let under = paces.at(&making.worktree, step);
        let plan = paces.plans.lock().get(&making.worktree).cloned();
        let after = plan.map(|plan| after(making.stage, &plan));
        let store = self.store.lock();
        let (since, count) = (under.since, under.count);
        pace::pace(&store, &making.project, (timed(step), after.as_deref()), since, count)
    }

    /// Notes how long `making`'s step under way took, as the making moves on from it.
    pub(super) fn making_took(&self, making: &Making) {
        let step = making.stage.said();
        let under = self.cloud.makings.paces.at(&making.worktree, step);
        let took = Pace::now().saturating_sub(under.since);
        if let Err(error) = self.store.lock().took(&making.project, timed(step), took) {
            log::warn!("couldn't note how long making {} took: {error}", making.name);
        }
    }

    /// Says the tool at work counted `count` of `making`'s step under way, `step`.
    pub(super) fn making_counted(&self, making: &Making, step: ContainerStep, count: Option<Count>) {
        (self.cloud.makings.paces).counted(&making.worktree, step, count);
        self.follows.changed(&making.project);
    }
}
