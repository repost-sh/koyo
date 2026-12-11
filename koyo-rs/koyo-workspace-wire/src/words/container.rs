//! How a worktree's container stands, in the words of its row (`docs/cloud.md` 6.1): the step of
//! its making under way, which the row says beside a spinner, with no "…", as what it does; or
//! the one that failed. A save's steps that a making takes too are said in these words
//! (`words::environment`).

use crate::container::{ContainerState, ContainerStep};

impl ContainerState {
    /// What the row of a worktree says of it: "Building the environment", "Installing",
    /// "Couldn't install dependencies"; nothing once it runs.
    pub fn sentence(&self) -> Option<String> {
        match self {
            ContainerState::Working { step, .. } => Some(step.working()),
            ContainerState::Running => None,
            ContainerState::Failed { step, detail } => Some(step.failed(detail)),
        }
    }
}

impl ContainerStep {
    /// The step under way, as the row says it beside its spinner: "Making the container".
    pub(super) fn working(self) -> String {
        match self {
            ContainerStep::Environment => "Building the environment",
            ContainerStep::Container => "Making the container",
            ContainerStep::Install => "Installing",
            ContainerStep::Services => "Starting services",
            ContainerStep::Start => "Starting",
        }
        .to_owned()
    }

    fn failed(self, detail: &str) -> String {
        match self {
            ContainerStep::Environment => "Couldn't build the environment".to_owned(),
            ContainerStep::Container => "Couldn't make the container".to_owned(),
            ContainerStep::Install => "Couldn't install dependencies".to_owned(),
            ContainerStep::Services => format!("Couldn't start services: {detail}."),
            ContainerStep::Start => format!("Couldn't start: {detail}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_reads_as_the_row_says_it() {
        let pace = crate::pace::Pace {
            since: 0,
            count: None,
            takes: None,
            after: None,
        };
        let working = |step| ContainerState::Working { step, pace }.sentence();
        assert_eq!(
            working(ContainerStep::Environment).as_deref(),
            Some("Building the environment")
        );
        assert_eq!(
            working(ContainerStep::Container).as_deref(),
            Some("Making the container")
        );
        assert_eq!(working(ContainerStep::Install).as_deref(), Some("Installing"));
        assert_eq!(
            working(ContainerStep::Services).as_deref(),
            Some("Starting services")
        );
        assert_eq!(working(ContainerStep::Start).as_deref(), Some("Starting"));
        assert_eq!(ContainerState::Running.sentence(), None);
        let failed = |step, detail: &str| {
            let detail = detail.to_owned();
            ContainerState::Failed { step, detail }.sentence()
        };
        assert_eq!(
            failed(ContainerStep::Install, "install exited with 1").as_deref(),
            Some("Couldn't install dependencies")
        );
        assert_eq!(
            failed(ContainerStep::Services, "docker compose up exited with 1").as_deref(),
            Some("Couldn't start services: docker compose up exited with 1.")
        );
        assert_eq!(
            failed(ContainerStep::Start, "start exited with 1").as_deref(),
            Some("Couldn't start: start exited with 1.")
        );
    }
}
