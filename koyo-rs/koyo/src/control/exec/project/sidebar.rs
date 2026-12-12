//! Projects in the sidebar: listed, selected and reordered, each on the project its resolver
//! found.

use koyo_app_control::ControlError;
use koyo_app_control::ops::project::{
    ProjectListOutput, ProjectMoveInput, ProjectOrder, ProjectOutput,
};
use serde_json::Value;

use super::super::output;
use crate::control::seen::Seen;

/// Every project, with its worktrees.
pub(crate) fn list(seen: &Seen) -> Result<Value, ControlError> {
    output(&ProjectListOutput {
        projects: seen.projects()?,
    })
}

/// Selects the project `selector` names.
pub(crate) fn select(seen: &mut Seen, selector: &str) -> Result<Value, ControlError> {
    let project = seen.project(Some(selector))?;
    seen.select_project(&project)?;
    output(&ProjectOutput {
        project: seen.project_info(&project)?,
    })
}

/// Moves the project `input` names to its place `to` in the sidebar, the last when past it.
pub(crate) fn move_to(seen: &mut Seen, input: &ProjectMoveInput) -> Result<Value, ControlError> {
    let project = seen.project(Some(&input.project))?;
    let to = usize::try_from(input.to).unwrap_or(usize::MAX);
    let paths = seen.move_project(&project, to)?;
    output(&ProjectOrder {
        projects: paths
            .iter()
            .map(|path| path.display().to_string())
            .collect(),
    })
}
