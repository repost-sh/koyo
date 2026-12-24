//! New Worktree and Delete on the host's project (`phone_host fixtures`): what its new worktrees
//! start from and where they go, the pool's Linux servers (none on a Mac alone), the files git
//! ignores it offers, what a name makes, a worktree made on a new branch from the default, what
//! deleting it loses, and deleting it, until the home lists it no more.

use std::path::Path;

use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::{Answer, NewWorktree, On, Project, Request};
use koyo_workspace_control::{Prefix, Start};

use super::{Recorder, put};
use crate::homes;
use crate::host::Failed;

/// Captures what `phone` answers as New Worktree and Delete go on `project` of the host, the
/// device `device`, the main checkout of `listed`, as the pool's list has it.
pub fn capture(
    phone: &Recorder,
    out: &Path,
    device: DeviceId,
    (project, listed): (&Path, &Project),
) -> Result<(), Failed> {
    let asked = Request::Branches {
        host: device,
        project: project.to_owned(),
        prefix: Prefix::None,
    };
    let bases = phone.ask(asked);
    put(out, "answer-branches.json", outcome(&bases).into_bytes())?;
    let Ok(Answer::Branches(bases)) = bases else {
        return Err(format!("the branches were answered {bases:?}").into());
    };
    let servers = phone.ask(Request::Servers { host: device });
    put(out, "answer-servers.json", outcome(&servers).into_bytes())?;
    let offered = Request::OfferedFiles {
        host: device,
        project: project.to_owned(),
    };
    put(out, "answer-offered-files.json", outcome(&phone.ask(offered)).into_bytes())?;
    let start = Start::NewBranch {
        base: bases.default.clone().ok_or("the project has no default branch")?,
        prefix: bases.prefix.clone(),
    };
    let preview = Request::Preview {
        name: "Fix login".to_owned(),
        start: start.clone(),
        folder: Some(bases.folder.clone()),
    };
    put(out, "answer-preview.json", outcome(&phone.ask(preview)).into_bytes())?;
    let new = NewWorktree {
        host: device,
        project: project.to_owned(),
        key: listed.key.clone(),
        project_name: listed.name.clone(),
        name: "Fix login".to_owned(),
        start,
        on: On::Host,
    };
    let made = phone.ask(Request::CreateWorktree(new));
    put(out, "answer-created.json", outcome(&made).into_bytes())?;
    let Ok(Answer::Created(made)) = made else {
        return Err(format!("a new worktree was answered {made:?}").into());
    };
    phone.until("the worktree made in the home", |update| {
        homes::at(homes::of(update)?, &made.checkout.path).map(drop)
    })?;
    let inspected = phone.ask(Request::InspectWorktree {
        host: device,
        project: project.to_owned(),
        worktree: made.checkout.id.clone(),
    });
    put(out, "answer-inspected.json", outcome(&inspected).into_bytes())?;
    let Ok(Answer::Inspected(deleting)) = inspected else {
        return Err(format!("what deleting loses was answered {inspected:?}").into());
    };
    let deleted = phone.ask(Request::DeleteWorktree {
        host: device,
        project: project.to_owned(),
        worktree: made.checkout.id.clone(),
        loss: deleting.loss,
        delete_branch: deleting.delete_branch,
    });
    put(out, "answer-deleted.json", outcome(&deleted).into_bytes())?;
    phone.until("the worktree deleted gone from the home", |update| {
        let home = homes::of(update)?;
        homes::at(home, &made.checkout.path).is_none().then_some(())
    })
}
