//! An environment's setup under way, as its worktree's row and the Environment panel both say it
//! (`docs/cloud.md` 4.2, 6.3); and its save, in the words of the panel: each step it takes on a
//! line of its own, said as what it does, beside a spinner or a check, with no "…", a step a
//! worktree's making takes too in the words its row says it in (6.1); that it's saved; or what
//! failed.

use crate::container::{ContainerStep, ProjectPart};
use crate::environment::{ENVIRONMENT_BRANCH, Save, SaveFailure, SaveStep, Setting};

impl Setting {
    /// What the setup's worktree's row and its Environment panel say of it, in the project
    /// `project`, beside a spinner: "Making monorepo's container", "Setting up monorepo's
    /// environment".
    pub fn sentence(self, project: &str) -> String {
        match self {
            Setting::Container => format!("Making {project}'s container"),
            Setting::Agent => format!("Setting up {project}'s environment"),
        }
    }
}

impl Save {
    /// What the panel says of it under its steps once it's saved or failed: "Saved on
    /// koyo/environment. Merge it to use it everywhere."; "Couldn't make the environment: install
    /// failed.", the project's output shown under it, or why Koyo's own work failed, in its
    /// line. Nothing while it's unsaved, where the panel offers **Save**, or under way, where its
    /// steps say it ([`SaveStep::working`]).
    pub fn sentence(&self) -> Option<String> {
        match self {
            Save::Unsaved | Save::Saving { .. } => None,
            Save::Saved => Some(format!(
                "Saved on {ENVIRONMENT_BRANCH}. Merge it to use it everywhere."
            )),
            Save::Failed { step, failure, .. } => Some(step.failed(failure)),
        }
    }
}

impl SaveStep {
    /// The step, as the panel says it: what it does, "Trying it in a fresh container",
    /// "Installing"; a step a worktree's making takes too as its row says it.
    pub fn working(self) -> String {
        match self {
            SaveStep::Environment => ContainerStep::Environment.working(),
            SaveStep::Container => "Trying it in a fresh container".to_owned(),
            SaveStep::Install => ContainerStep::Install.working(),
            SaveStep::Services => ContainerStep::Services.working(),
            SaveStep::Start => ContainerStep::Start.working(),
            SaveStep::Branch => format!("Saving on {ENVIRONMENT_BRANCH}"),
        }
    }

    /// What failed, as `failure` says, as it says it: the project's `install` by its name,
    /// whichever step ran it, the environment's making or the container's own; any other part
    /// of the project's that failed, its Nix, its services or `start`, as its detail says; and
    /// why Koyo's own work failed.
    fn failed(self, failure: &SaveFailure) -> String {
        let why = match failure {
            SaveFailure::Koyo { why } => why,
            SaveFailure::Project {
                part: ProjectPart::Install,
                ..
            } => "install failed",
            SaveFailure::Project { detail, .. } => detail,
        };
        match self {
            SaveStep::Branch => format!("Couldn't save on {ENVIRONMENT_BRANCH}: {why}."),
            _ => format!("Couldn't make the environment: {why}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_reads_as_the_panel_says_it() {
        assert_eq!(Save::Unsaved.sentence(), None);
        let saving = Save::Saving {
            done: vec![SaveStep::Environment, SaveStep::Container],
            step: SaveStep::Install,
            pace: crate::pace::Pace {
                since: 0,
                count: None,
                takes: None,
                after: None,
            },
        };
        assert_eq!(saving.sentence(), None, "its steps say it");
        let said = [
            SaveStep::Environment,
            SaveStep::Container,
            SaveStep::Install,
            SaveStep::Services,
            SaveStep::Start,
            SaveStep::Branch,
        ]
        .map(SaveStep::working);
        let steps = [
            "Building the environment",
            "Trying it in a fresh container",
            "Installing",
            "Starting services",
            "Starting",
            "Saving on koyo/environment",
        ];
        assert_eq!(said, steps);
        assert_eq!(
            Save::Saved.sentence().as_deref(),
            Some("Saved on koyo/environment. Merge it to use it everywhere.")
        );
        let failed = |step, failure| {
            (Save::Failed {
                done: Vec::new(),
                step,
                failure,
            })
            .sentence()
        };
        let project = |part, detail: &str| SaveFailure::Project {
            part,
            detail: detail.to_owned(),
            output: String::new(),
        };
        let install = || project(ProjectPart::Install, "install exited with 1");
        let (up, nix) = ("docker compose up exited with 1", "nix print-dev-env exited with 1");
        let koyo = |why: &str| SaveFailure::Koyo { why: why.to_owned() };
        assert_eq!(
            failed(SaveStep::Install, install()).as_deref(),
            Some("Couldn't make the environment: install failed.")
        );
        assert_eq!(
            failed(SaveStep::Environment, install()).as_deref(),
            Some("Couldn't make the environment: install failed."),
            "install failed as the environment was built"
        );
        assert_eq!(
            failed(SaveStep::Services, project(ProjectPart::Services, up)).as_deref(),
            Some("Couldn't make the environment: docker compose up exited with 1.")
        );
        assert_eq!(
            failed(SaveStep::Start, project(ProjectPart::Start, "start exited with 1")).as_deref(),
            Some("Couldn't make the environment: start exited with 1.")
        );
        assert_eq!(
            failed(SaveStep::Environment, project(ProjectPart::Nix, nix)).as_deref(),
            Some("Couldn't make the environment: nix print-dev-env exited with 1.")
        );
        assert_eq!(
            failed(SaveStep::Install, koyo(".koyo/koyo.yml can't be read")).as_deref(),
            Some("Couldn't make the environment: .koyo/koyo.yml can't be read."),
            "Koyo's own work at install isn't install's failure"
        );
        let moved = "cannot lock ref 'refs/heads/koyo/environment'";
        assert_eq!(
            failed(SaveStep::Branch, koyo(moved)).as_deref(),
            Some("Couldn't save on koyo/environment: cannot lock ref 'refs/heads/koyo/environment'.")
        );
    }
}
