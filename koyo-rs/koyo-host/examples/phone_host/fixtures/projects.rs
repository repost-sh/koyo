//! The host's projects through the phone (`phone_host fixtures`): followed as one list with the
//! worktrees of each, and the update a new worktree brings, which New Worktree's project is taken
//! from.

use std::path::Path;

use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::{Project, Request, Update};

use super::{Recorder, put};
use crate::host::{Failed, Host, git};

/// The host's projects followed, as one list with the worktrees of each, and the update a new
/// worktree of a project brings, once the project the host's Mac adds is listed with its own:
/// the list it gives.
pub fn capture(
    on: &Host,
    phone: &Recorder,
    out: &Path,
    host: DeviceId,
    project: &Path,
) -> Result<Vec<Project>, Failed> {
    put(
        out,
        "answer-projects.json",
        outcome(&phone.ask(Request::Projects { host })).into_bytes(),
    )?;
    on.project("site")?;
    phone.until(
        "the project the host's Mac added, with its worktrees",
        |update| match update {
            Update::Projects(projects)
                if projects.len() > 1
                    && projects.iter().all(|listed| !listed.worktrees.is_empty()) =>
            {
                Some(())
            }
            _ => None,
        },
    )?;
    let side = project.with_file_name("koyo-side");
    let side_text = side.display().to_string();
    git(
        project,
        &["worktree", "add", "-q", "-b", "side", &side_text],
    )?;
    let projects = phone.until("the new worktree", |update| match update {
        Update::Projects(projects) if projects.iter().any(|listed| listed.worktrees.len() > 1) => {
            Some(projects.clone())
        }
        _ => None,
    })?;
    put(out, "update-projects.json", serde_json::to_vec(&Update::Projects(projects.clone()))?)?;
    Ok(projects)
}
