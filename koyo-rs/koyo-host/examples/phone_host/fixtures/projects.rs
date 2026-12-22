//! The host's projects through the phone (`phone_host fixtures`): the home followed, which lists
//! them with the worktrees of each, the main checkout's layout before it, none while the Mac's app
//! never answered, and the home a worktree the host's Mac makes brings, which New Worktree's
//! project is taken from.

use std::path::Path;

use koyo_gateway_control::DeviceId;
use koyo_phone::{Answer, Home, Project, Request, Update};
use koyo_workspace_control::{Ref, Start};

use super::{Recorder, put};
use crate::homes;
use crate::host::{Failed, Host};

/// The home followed on the host, which lists its projects with the worktrees of each, the
/// layout handed on before it of a worktree of the Mac whose app doesn't run, kept in `out`, and
/// the home a worktree the host's Mac makes of a project brings, once the project it adds is listed
/// with its own: the projects it lists. The worktree is made through the workspace service, which
/// tells its followers at once, as a worktree made outside it is told only once the system says
/// its git folder changed.
pub fn capture(
    on: &Host,
    phone: &Recorder,
    out: &Path,
    host: DeviceId,
    project: &Path,
) -> Result<Vec<Project>, Failed> {
    let followed = phone.ask(Request::Home { host })?;
    if followed != Answer::Done {
        return Err(format!("following the home was answered {followed:?}").into());
    }
    let alone = phone.until("a worktree standing alone", |update| match update {
        Update::Layout { layout: None, .. } => Some(update.clone()),
        _ => None,
    })?;
    put(out, "update-layout-none.json", serde_json::to_vec(&alone)?)?;
    on.project("site")?;
    phone.until(
        "the project the host's Mac added, with its worktrees",
        |update| {
            let projects = listed(homes::of(update)?);
            (projects.len() > 1).then_some(())
        },
    )?;
    let side = Start::NewBranch {
        base: Ref::Local {
            branch: "main".to_owned(),
        },
        prefix: None,
    };
    on.local()?.create_worktree(project, "side", side)?;
    phone.until("the new worktree", |update| {
        let projects = listed(homes::of(update)?);
        projects
            .iter()
            .any(|listed| listed.worktrees.len() > 1)
            .then_some(projects)
    })
}

/// The projects `home` lists, each once.
fn listed(home: &Home) -> Vec<Project> {
    let mut projects: Vec<Project> = Vec::new();
    for listed in home.projects() {
        if !projects.iter().any(|project| project.key == listed.key) {
            projects.push(listed.project());
        }
    }
    projects
}
