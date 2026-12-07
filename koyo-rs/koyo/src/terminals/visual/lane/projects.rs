//! The sidebar on a lane (RA-E): a section a host, headed once there are two; a project added on
//! the other host by its path there, and a folder in no repository refused; a worktree made and
//! deleted there; the other host away and back; and all of it there again in the next run.

use std::path::PathBuf;

use gpui_kit::AnyWindowHandle;

use super::super::drive::act;
use crate::hosts::Hosts;
use crate::modal;
use crate::place::{HostId, WorktreeId};
use crate::projects::AddProject;
use crate::remote_access::{Shown, remote_access};
use crate::shell::add_project::AddProjectDialog;
use crate::shell::sidebar::foot::new_commands;
use crate::visual::Result;
use crate::visual::lane::{Lane, Ran, Step};

/// RA-E-01: with the other host joined, a section a host, each headed by its name.
pub fn sections(lane: &mut Lane, _: &Step) -> Ran {
    let member = lane.member()?;
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    let shell = lane.drawn.shell.clone();
    let headings: Vec<Option<String>> = lane.drawn.cx.read(|cx| {
        (shell.read(cx).host_sections(cx).into_iter())
            .map(|section| section.heading.map(|(name, _)| name))
            .collect()
    });
    let this = lane.drawn.cx.read(|cx| Hosts::global(cx).this().name().to_owned());
    let name = lane.plan.host.clone();
    lane.expect(headings.len() == 2, format!("two sections, not {}", headings.len()))?;
    lane.expect(headings[0].as_deref() == Some(this.as_str()), format!("the first headed {this}"))?;
    let theirs = lane.drawn.heading_of(member).map(|(name, _)| name);
    lane.expect(theirs.as_deref() == Some(name.as_str()), format!("a section headed {name}"))?;
    Ok(format!("two sections, headed {this} and {name}"))
}

/// RA-E-02: before any host joins, the sidebar as it was: one section, with no heading.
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
    let shell = lane.drawn.shell.clone();
    let headed = lane.drawn.cx.read(|cx| {
        let sections = shell.read(cx).host_sections(cx);
        (sections.len(), sections.iter().any(|section| section.heading.is_some()))
    });
    lane.expect(headed == (1, false), format!("one section and no heading, not {headed:?}"))?;
    Ok("one section, no host heading".into())
}

/// RA-E-03: the plan's project added on the other host by its path there, from its section's
/// row while it lists none, else from New Project on the host: listed under its section with its
/// main checkout.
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
    let under = in_section(lane, member, &id);
    lane.expect(under, format!("{project} under {}", lane.plan.host))?;
    let checkout = words.iter().any(|word| word.contains("checkout") && word.contains(&project));
    lane.expect(checkout, "its main checkout listed")?;
    Ok(format!("{project} listed under {}, with its main checkout", lane.plan.host))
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
    let id = WorktreeId {
        host: member,
        path: PathBuf::from(&path),
    };
    let shell = lane.drawn.shell.clone();
    let listed = lane.drawn.cx.read(|cx| shell.read(cx).workspace.project_index(&id).is_some());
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

/// Opens Add Project on `host` as a person does: from its section's row while it lists no
/// project of the space shown, else from New Project on the host, as the + and the File menu
/// offer it. The dialog's window.
fn open_add_project(lane: &mut Lane, host: HostId) -> Result<AnyWindowHandle> {
    let shell = lane.drawn.shell.clone();
    let empty = lane.drawn.cx.read(|cx| {
        (shell.read(cx).host_sections(cx).into_iter())
            .find(|section| section.host == host)
            .is_some_and(|section| section.projects.is_empty())
    });
    if empty {
        let name = lane.plan.host.clone();
        lane.saw(format!("pressed: the Add project row under {name}"));
        let window = lane.drawn.window;
        lane.click_noted(window, &format!("sidebar-add-project-{name}"))?;
    } else {
        let entry = lane.drawn.cx.read(|cx| {
            (new_commands(cx).projects.into_iter())
                .find(|entry| entry.action.partial_eq(&AddProject(host)))
        });
        let entry = entry.ok_or("the menus offer no New Project on the host")?;
        lane.saw(format!("chose: {}{}", entry.name, if entry.disabled { " (greyed)" } else { "" }));
        lane.expect(!entry.disabled, format!("\"{}\" not greyed", entry.name))?;
        act(&mut lane.drawn, entry.action)?;
    }
    lane.until("Add Project open", |drawn| {
        Ok(drawn.cx.read(modal::current::<AddProjectDialog>).is_some())
    })?;
    lane.dialog()
}

/// Whether the project `id` is under `host`'s section.
fn in_section(lane: &Lane, host: HostId, id: &WorktreeId) -> bool {
    let shell = lane.drawn.shell.clone();
    lane.drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let at = shell.workspace.project_index(id);
        (shell.host_sections(cx).into_iter())
            .any(|section| section.host == host && at.is_some_and(|at| section.projects.contains(&at)))
    })
}

