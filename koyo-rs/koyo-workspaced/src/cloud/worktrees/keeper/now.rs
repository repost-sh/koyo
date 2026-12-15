//! How a keeper finds its container, as the worktree's row says it (`docs/cloud.md` 6.1): running;
//! working, installing while `install` is due there, as after a move made it, or starting, as its
//! start sequence runs or it restarts, since the step began; or failed at one of those, saying
//! why. Asked to restart
//! or to run its start sequence again, a keeper says it's working from the moment it's asked.

use koyo_workspace_control::{
    Code, ContainerFailure, ContainerState, ContainerStep, Failure, Pace,
};

use super::{Ask, Keepers, Kept};
use crate::service::Service;

/// How its keeper finds a container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Now {
    Running,
    /// Its start sequence runs at `step`, begun at `since`, in seconds since 1970, or it
    /// restarts.
    Working { step: ContainerStep, since: u64 },
    /// Its start sequence failed at `step`, as `failure` says.
    Failed {
        step: ContainerStep,
        failure: ContainerFailure,
    },
}

impl Now {
    /// At work at `step` from now on.
    pub(super) fn working(step: ContainerStep) -> Now {
        Now::Working {
            step,
            since: Pace::now(),
        }
    }
}

impl Keepers {
    /// The container `name` as its row says it: running, working at a step, or failed at one,
    /// as its keeper finds it; running when it has none.
    pub fn said(&self, name: &str) -> ContainerState {
        let now = (self.kept.lock().get(name)).map(|kept| kept.now.lock().clone());
        match now {
            Some(Now::Working { step, since }) => {
                let pace = Pace {
                    since,
                    count: None,
                    takes: None,
                    after: None,
                };
                ContainerState::Working { step, pace }
            }
            Some(Now::Failed { step, failure }) => ContainerState::Failed { step, failure },
            Some(Now::Running) | None => ContainerState::Running,
        }
    }
}

impl Kept {
    /// Asks its keeper to restart the container, which says it's starting from now on: refused
    /// while it works.
    pub fn restart(&self) -> Result<(), Failure> {
        let mut now = self.now.lock();
        if matches!(*now, Now::Working { .. }) {
            return Err(Failure::new(Code::Refused, "Its container is starting."));
        }
        *now = Now::working(ContainerStep::Start);
        let _ = self.asks.send(Ask::Restart);
        Ok(())
    }

    /// Asks its keeper to run the start sequence again, after one that failed, which says it
    /// works at the step that failed from now on: whether it had failed.
    pub fn start_again(&self) -> bool {
        let mut now = self.now.lock();
        let Now::Failed { step, .. } = *now else {
            return false;
        };
        *now = Now::working(step);
        let _ = self.asks.send(Ask::StartAgain);
        true
    }
}

impl Service {
    /// Runs `kept`'s container's start sequence, saying the step it works at meanwhile.
    pub(super) fn start_kept(&self, kept: &Kept) {
        let working = |step| self.say(kept, Now::working(step));
        let now = match self.start_sequence(&kept.name, &working) {
            Ok(()) => Now::Running,
            Err((step, failed)) => {
                let failure = ContainerFailure::from(failed);
                log::warn!("{} didn't start: {failure:?}", kept.name);
                Now::Failed { step, failure }
            }
        };
        self.say(kept, now);
    }

    /// Says `kept`'s container is `now`, telling the project's followers when it wasn't.
    pub(super) fn say(&self, kept: &Kept, now: Now) {
        let changed = {
            let mut was = kept.now.lock();
            let changed = *was != now;
            *was = now;
            changed
        };
        if changed {
            self.follows.changed(&kept.project);
            self.editor_container(&kept.name, &self.cloud.keepers.said(&kept.name));
        }
    }
}
