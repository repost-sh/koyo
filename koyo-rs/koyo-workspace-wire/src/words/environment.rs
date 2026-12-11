//! An environment's setup under way, as its worktree's row and the Environment panel both say it
//! (`docs/cloud.md` 4.2, 6.3); and its save, in the words of the panel: that it's made from
//! scratch, with each step said as a worktree's row says it (6.1), beside a spinner or a check,
//! with no "…"; that it's saved; or what failed.

use crate::container::ContainerStep;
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
    /// What the panel says of it: "Making the environment from scratch", its steps said under it
    /// ([`SaveStep::working`]); "Saved on koyo/environment. Merge it to use it everywhere.";
    /// "Couldn't make the environment: install failed.", the project's output shown under it, or
    /// why Koyo's own work failed, in its line. Nothing while it's unsaved, where the panel offers
    /// **Save**.
    pub fn sentence(&self) -> Option<String> {
        match self {
            Save::Unsaved => None,
            Save::Saving { .. } => Some(Save::making()),
            Save::Saved => Some(format!(
                "Saved on {ENVIRONMENT_BRANCH}. Merge it to use it everywhere."
            )),
            Save::Failed { step, failure, .. } => Some(step.failed(failure)),
        }
    }

    /// A save, as the panel's checklist says it over its steps, under way or failed: "Making the
    /// environment from scratch".
    pub fn making() -> String {
        "Making the environment from scratch".to_owned()
    }
}

impl SaveStep {
    /// The step, in the project `project`'s environment's save, as a worktree's row says its
    /// container's making: "Installing dependencies".
    pub fn working(self, project: &str) -> String {
        match self {
            SaveStep::Environment => ContainerStep::Environment.working(project),
            SaveStep::Container => ContainerStep::Container.working(project),
            SaveStep::Install => ContainerStep::Install.working(project),
            SaveStep::Start => ContainerStep::Start.working(project),
            SaveStep::Branch => format!("Saving on {ENVIRONMENT_BRANCH}"),
        }
    }

    /// What failed, as `failure` says, as it says it: the project's `install` by its name; any
    /// other part of the project's that failed, its Nix, its services or `start`, as its detail
    /// says; and why Koyo's own work failed.
    fn failed(self, failure: &SaveFailure) -> String {
        let why = match failure {
            SaveFailure::Koyo { why } => why,
            SaveFailure::Project { detail, .. } => detail,
        };
        match (self, failure) {
            (SaveStep::Install, SaveFailure::Project { .. }) => {
                "Couldn't make the environment: install failed.".to_owned()
            }
            (SaveStep::Branch, _) => format!("Couldn't save on {ENVIRONMENT_BRANCH}: {why}."),
            (_, _) => format!("Couldn't make the environment: {why}."),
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
        };
        assert_eq!(
            saving.sentence().as_deref(),
            Some("Making the environment from scratch")
        );
        let working = |step: SaveStep| step.working("monorepo");
        assert_eq!(
            working(SaveStep::Environment),
            "Making monorepo's environment"
        );
        assert_eq!(working(SaveStep::Install), "Installing dependencies");
        assert_eq!(working(SaveStep::Branch), "Saving on koyo/environment");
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
        let project = |detail: &str| SaveFailure::Project {
            detail: detail.to_owned(),
            output: String::new(),
        };
        let koyo = |why: &str| SaveFailure::Koyo { why: why.to_owned() };
        assert_eq!(
            failed(SaveStep::Install, project("install exited with 1")).as_deref(),
            Some("Couldn't make the environment: install failed.")
        );
        assert_eq!(
            failed(SaveStep::Start, project("docker compose up exited with 1")).as_deref(),
            Some("Couldn't make the environment: docker compose up exited with 1.")
        );
        assert_eq!(
            failed(SaveStep::Start, project("start exited with 1")).as_deref(),
            Some("Couldn't make the environment: start exited with 1.")
        );
        assert_eq!(
            failed(SaveStep::Environment, project("nix print-dev-env exited with 1")).as_deref(),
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
