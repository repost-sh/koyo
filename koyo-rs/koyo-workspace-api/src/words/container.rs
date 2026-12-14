//! How a worktree's container stands, in the words of its row (`docs/cloud.md` 6.1): the step of
//! its making under way, which the row says beside a spinner, with no "…", as what it does; or
//! the one that failed, the project's `install` said as that whichever step ran it. A save's
//! steps that a making takes too are said in these words (`words::environment`).

use crate::container::{ContainerFailure, ContainerState, ContainerStep, ProjectPart};
use crate::environment::{Setting, sets_up};

/// What the row of a worktree of the project called `project`, `branch` checked out, says of
/// its container, `container`, as the Mac's sidebar says it: the step under way, or in the
/// worktree an agent sets the project's environment up in, its container being made as its
/// Environment panel says it, "Making monorepo's container", whatever the step; the step that
/// failed; nothing once it runs.
pub fn row(container: &ContainerState, branch: Option<&str>, project: &str) -> Option<String> {
    match container {
        ContainerState::Working { .. } if sets_up(Some(container), branch) => {
            Some(Setting::Container.sentence(project))
        }
        container => container.sentence(),
    }
}

impl ContainerState {
    /// What the row of a worktree says of it: "Building the environment", "Installing",
    /// "Couldn't install dependencies"; nothing once it runs.
    pub fn sentence(&self) -> Option<String> {
        match self {
            ContainerState::Working { step, .. } => Some(step.working()),
            ContainerState::Running => None,
            ContainerState::Failed { step, failure } => Some(step.failed(failure)),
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

    /// The step that failed, as `failure` says, as the row says it beside its X: the project's
    /// `install` as that, in the environment's making as in the container's own; any other
    /// failure as its step's, a later step's with why.
    fn failed(self, failure: &ContainerFailure) -> String {
        let (part, why) = match failure {
            ContainerFailure::Koyo { why } => (None, why),
            ContainerFailure::Project { part, detail } => (Some(*part), detail),
        };
        match (self, part) {
            (ContainerStep::Install, _) | (_, Some(ProjectPart::Install)) => {
                "Couldn't install dependencies".to_owned()
            }
            (ContainerStep::Environment, _) => "Couldn't build the environment".to_owned(),
            (ContainerStep::Container, _) => "Couldn't make the container".to_owned(),
            (ContainerStep::Services, _) => format!("Couldn't start services: {why}."),
            (ContainerStep::Start, _) => format!("Couldn't start: {why}."),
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
        let failed = |step, part, detail: &str| {
            let detail = detail.to_owned();
            let failure = ContainerFailure::Project { part, detail };
            ContainerState::Failed { step, failure }.sentence()
        };
        let install = |step| failed(step, ProjectPart::Install, "install exited with 1");
        assert_eq!(
            install(ContainerStep::Install).as_deref(),
            Some("Couldn't install dependencies")
        );
        assert_eq!(
            install(ContainerStep::Environment).as_deref(),
            Some("Couldn't install dependencies"),
            "install failed as the environment was built"
        );
        let nix = "nix print-dev-env exited with 1";
        assert_eq!(
            failed(ContainerStep::Environment, ProjectPart::Nix, nix).as_deref(),
            Some("Couldn't build the environment")
        );
        let up = "docker compose up exited with 1";
        assert_eq!(
            failed(ContainerStep::Services, ProjectPart::Services, up).as_deref(),
            Some("Couldn't start services: docker compose up exited with 1.")
        );
        assert_eq!(
            failed(ContainerStep::Start, ProjectPart::Start, "start exited with 1").as_deref(),
            Some("Couldn't start: start exited with 1.")
        );
        let koyo = ContainerFailure::Koyo {
            why: "No such instance".to_owned(),
        };
        let gone = ContainerState::Failed {
            step: ContainerStep::Start,
            failure: koyo,
        };
        assert_eq!(gone.sentence().as_deref(), Some("Couldn't start: No such instance."));
    }

    #[test]
    fn the_worktree_an_agent_sets_the_environment_up_in_says_its_container_is_made() {
        let pace = crate::pace::Pace {
            since: 0,
            count: None,
            takes: None,
            after: None,
        };
        let making = ContainerState::Working {
            step: ContainerStep::Install,
            pace,
        };
        let said = row(&making, Some("koyo/environment"), "monorepo");
        assert_eq!(said.as_deref(), Some("Making monorepo's container"));
        assert_eq!(row(&making, Some("fix-login"), "monorepo").as_deref(), Some("Installing"));
        assert_eq!(row(&ContainerState::Running, Some("koyo/environment"), "monorepo"), None);
    }

    #[test]
    fn a_worktree_in_cloud_on_koyo_environment_is_where_an_agent_sets_it_up() {
        let running = Some(&ContainerState::Running);
        assert!(sets_up(running, Some("koyo/environment")));
        assert!(!sets_up(running, Some("fix-login")), "another worktree in Cloud");
        assert!(!sets_up(running, None), "a detached one");
        assert!(!sets_up(None, Some("koyo/environment")), "a folder on that branch");
    }
}
