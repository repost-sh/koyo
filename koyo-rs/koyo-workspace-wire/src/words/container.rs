//! How a worktree's container stands, in the words of its row (`docs/cloud.md` 6.1): the step of
//! its making under way, which the row says beside a spinner, with no "…"; or the one that
//! failed; with the project's name where the step is the project's environment.

use crate::container::{ContainerState, ContainerStep};

impl ContainerState {
    /// What the row of a worktree of the project `project` says of it: "Making monorepo's
    /// environment", "Installing dependencies", "Couldn't install dependencies"; nothing once it
    /// runs.
    pub fn sentence(&self, project: &str) -> Option<String> {
        match self {
            ContainerState::Working { step } => Some(step.working(project)),
            ContainerState::Running => None,
            ContainerState::Failed { step, detail } => Some(step.failed(project, detail)),
        }
    }
}

impl ContainerStep {
    /// The step under way, as the row says it beside its spinner: "Making the container".
    pub(super) fn working(self, project: &str) -> String {
        match self {
            ContainerStep::Environment => format!("Making {project}'s environment"),
            ContainerStep::Container => "Making the container".to_owned(),
            ContainerStep::Install => "Installing dependencies".to_owned(),
            ContainerStep::Start => "Starting".to_owned(),
        }
    }

    fn failed(self, project: &str, detail: &str) -> String {
        match self {
            ContainerStep::Environment => format!("Couldn't make {project}'s environment"),
            ContainerStep::Container => "Couldn't make the container".to_owned(),
            ContainerStep::Install => "Couldn't install dependencies".to_owned(),
            ContainerStep::Start => format!("Couldn't start: {detail}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_reads_as_the_row_says_it() {
        let working = |step| ContainerState::Working { step }.sentence("monorepo");
        assert_eq!(
            working(ContainerStep::Environment).as_deref(),
            Some("Making monorepo's environment")
        );
        assert_eq!(
            working(ContainerStep::Container).as_deref(),
            Some("Making the container")
        );
        assert_eq!(
            working(ContainerStep::Install).as_deref(),
            Some("Installing dependencies")
        );
        assert_eq!(working(ContainerStep::Start).as_deref(), Some("Starting"));
        assert_eq!(ContainerState::Running.sentence("monorepo"), None);
        let failed = |step| {
            let detail = format!("{step:?} exited with 1").to_lowercase();
            ContainerState::Failed { step, detail }.sentence("monorepo")
        };
        assert_eq!(
            failed(ContainerStep::Install).as_deref(),
            Some("Couldn't install dependencies")
        );
        assert_eq!(
            failed(ContainerStep::Start).as_deref(),
            Some("Couldn't start: start exited with 1.")
        );
    }
}
