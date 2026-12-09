//! An environment's save, in the words of the Environment panel (`docs/cloud.md` 6.3): that it's
//! made from scratch, with the step under way said as a worktree's row says it (6.1); that it's
//! saved; or what failed.

use crate::container::ContainerStep;
use crate::environment::{ENVIRONMENT_BRANCH, Save, SaveStep};

impl Save {
    /// What the panel says of it: "Making the environment from scratch…", its step said under
    /// it ([`SaveStep::working`]); "Saved on koyo/environment. Merge it to use it everywhere.";
    /// "Couldn't make the environment: install failed.", its output shown under it. Nothing while
    /// it's unsaved, where the panel offers **Save**.
    pub fn sentence(&self) -> Option<String> {
        match self {
            Save::Unsaved => None,
            Save::Saving { .. } => Some("Making the environment from scratch…".to_owned()),
            Save::Saved => Some(format!(
                "Saved on {ENVIRONMENT_BRANCH}. Merge it to use it everywhere."
            )),
            Save::Failed { step, detail, .. } => Some(step.failed(detail)),
        }
    }
}

impl SaveStep {
    /// The step under way, in the project `project`'s environment's save, as a worktree's row
    /// says its container's making: "Installing dependencies…".
    pub fn working(self, project: &str) -> String {
        match self {
            SaveStep::Environment => ContainerStep::Environment.working(project),
            SaveStep::Container => ContainerStep::Container.working(project),
            SaveStep::Install => ContainerStep::Install.working(project),
            SaveStep::Start => ContainerStep::Start.working(project),
            SaveStep::Branch => format!("Saving on {ENVIRONMENT_BRANCH}…"),
        }
    }

    /// What failed, from `detail`, as it says it: a script by its name, and what stopped
    /// anything else.
    fn failed(self, detail: &str) -> String {
        match self {
            SaveStep::Environment | SaveStep::Container => {
                format!("Couldn't make the environment: {detail}.")
            }
            SaveStep::Install => "Couldn't make the environment: install failed.".to_owned(),
            SaveStep::Start => "Couldn't make the environment: start failed.".to_owned(),
            SaveStep::Branch => format!("Couldn't save on {ENVIRONMENT_BRANCH}: {detail}."),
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
            step: SaveStep::Install,
        };
        assert_eq!(
            saving.sentence().as_deref(),
            Some("Making the environment from scratch…")
        );
        let working = |step: SaveStep| step.working("monorepo");
        assert_eq!(
            working(SaveStep::Environment),
            "Making monorepo's environment…"
        );
        assert_eq!(working(SaveStep::Install), "Installing dependencies…");
        assert_eq!(working(SaveStep::Branch), "Saving on koyo/environment…");
        assert_eq!(
            Save::Saved.sentence().as_deref(),
            Some("Saved on koyo/environment. Merge it to use it everywhere.")
        );
        let failed = |step, detail: &str| {
            let output = String::new();
            let detail = detail.to_owned();
            (Save::Failed {
                step,
                detail,
                output,
            })
            .sentence()
        };
        assert_eq!(
            failed(SaveStep::Install, "install exited with 1").as_deref(),
            Some("Couldn't make the environment: install failed.")
        );
        assert_eq!(
            failed(SaveStep::Environment, "nix print-dev-env exited with 1").as_deref(),
            Some("Couldn't make the environment: nix print-dev-env exited with 1.")
        );
        let moved = "cannot lock ref 'refs/heads/koyo/environment'";
        assert_eq!(
            failed(SaveStep::Branch, moved).as_deref(),
            Some("Couldn't save on koyo/environment: cannot lock ref 'refs/heads/koyo/environment'.")
        );
    }
}
