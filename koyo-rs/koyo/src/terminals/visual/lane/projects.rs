//! The sidebar on a lane (RA-E): one list of projects, whichever hosts hold them; a project
//! added on the other host by its path there, and a folder in no repository refused; a worktree
//! made and deleted there; the other host away and back; and all of it there again in the next
//! run.

use std::path::PathBuf;

use gpui_kit::AnyWindowHandle;

use super::super::drive::act;
use crate::modal;
use crate::place::{HostId, Seat};
use crate::projects::AddProject;
use crate::remote_access::{Shown, remote_access};
use crate::shell::add_project::AddProjectDialog;
use crate::shell::sidebar::foot::new_commands;
use crate::visual::Result;
use crate::visual::lane::{Lane, Ran, Step};

/// RA-E-01: with the other host joined, the sidebar is one list of projects, under no host's
/// name (`docs/hosts.md` 3.1).
pub fn joined(lane: &mut Lane, _: &Step) -> Ran {
    lane.member()?;
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    Ok(format!("{} joined; the sidebar one list of {} rows", lane.plan.host, words.len()))
}

/// RA-E-02: before any host joins, the sidebar is one list of projects.
pub fn alone(lane: &mut Lane, _: &Step) -> Ran {
    lane.until("remote access read, and its devices if it's on", |drawn| {
        Ok(drawn.cx.read(|cx| match remote_access(cx).read(cx).shown() {
            Shown::Off | Shown::Unknown(_) => true,
            Shown::On { members, .. } => members.is_some(),
            Shown::Reading => false,
        }))
    })?;
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    Ok(format!("one list of {} rows", words.len()))
}

/// RA-E-03: the plan's project added on the other host by its path there, from New Project on
/// the host: listed with its main checkout there.
pub fn added(lane: &mut Lane, _: &Step) -> Ran {
    let member = lane.member()?;
    let dialog = open_add_project(lane, member)?;
    let project = lane.plan.project.clone();
    lane.type_in(dialog, &project)?;
    lane.picture("-typed")?;
    lane.press_in(dialog, "enter")?;
    lane.until("the dialog to close, or the host to refuse", |drawn| {
        Ok(drawn.cx.read(|cx| match modal::current::<AddProjectDialog>(cx) {
            Some(dialog) => dialog.read(cx).refused.is_some(),
            None => true,
        }))
    })?;
    if let Some(refused) = refused_now(lane) {
        lane.saw(format!("the dialog said: {refused}"));
        lane.close_dialog()?;
        return Err(format!("{} refused it: {refused}", lane.plan.host));
    }
    let id = lane.project_on(member)?;
    lane.select_main(&id)?;
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    let checkout = words.iter().any(|word| word.contains("checkout") && word.contains(&project));
    lane.expect(checkout, "its main checkout listed")?;
    Ok(format!("{project} listed, with its main checkout on {}", lane.plan.host))
}

/// RA-E-04: a folder in no repository on the other host: the dialog says why, in the host's
/// words, and nothing's listed.
pub fn refused(lane: &mut Lane, _: &Step) -> Ran {
    let member = lane.member()?;
    let dialog = open_add_project(lane, member)?;
    let path = lane.plan.no_repository.clone();
    lane.type_in(dialog, &path)?;
    lane.press_in(dialog, "enter")?;
    lane.until("the host's answer", |drawn| {
        Ok(drawn.cx.read(|cx| {
            modal::current::<AddProjectDialog>(cx)
                .is_none_or(|dialog| dialog.read(cx).refused.is_some())
        }))
    })?;
    let said = refused_now(lane);
    lane.picture("")?;
    lane.close_dialog()?;
    let id = Seat {
        host: member,
        path: PathBuf::from(&path),
    };
    let shell = lane.drawn.shell.clone();
    let listed = lane.drawn.cx.read(|cx| shell.read(cx).workspace.project_at(&id).is_some());
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    let said = said.ok_or("the dialog closed: the host took it")?;
    lane.saw(format!("the dialog said: {said}"));
    lane.expect(!said.trim().is_empty(), "a sentence saying why")?;
    lane.expect(!listed, format!("{path} not listed"))?;
    Ok(format!("refused: \"{said}\"; nothing listed"))
}

/// What the Add Project dialog says the host refused, while it's open.
fn refused_now(lane: &Lane) -> Option<String> {
    lane.drawn.cx.read(|cx| {
        let dialog = modal::current::<AddProjectDialog>(cx)?;
        dialog.read(cx).refused.as_ref().map(ToString::to_string)
    })
}

/// Opens Add Project on `host` as a person does, from New Project on the host, as the + and the
/// File menu offer it. The dialog's window.
fn open_add_project(lane: &mut Lane, host: HostId) -> Result<AnyWindowHandle> {
    let entry = lane.drawn.cx.read(|cx| {
        (new_commands(cx).projects.into_iter())
            .find(|entry| entry.action.partial_eq(&AddProject(host)))
    });
    let entry = entry.ok_or("the menus offer no New Project on the host")?;
    lane.saw(format!("chose: {}{}", entry.name, if entry.disabled { " (greyed)" } else { "" }));
    lane.expect(!entry.disabled, format!("\"{}\" not greyed", entry.name))?;
    act(&mut lane.drawn, entry.action)?;
    lane.until("Add Project open", |drawn| {
        Ok(drawn.cx.read(modal::current::<AddProjectDialog>).is_some())
    })?;
    lane.dialog()
}
