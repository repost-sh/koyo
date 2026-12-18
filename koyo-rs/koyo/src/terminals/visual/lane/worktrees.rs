//! A worktree on the other host (RA-E-05, RA-E-06): made with the New Worktree dialog in its
//! folder for worktrees there, then deleted with a terminal running in it, which the question
//! names.

use super::super::drive::act;
use super::{open_terminal, start_long};
use crate::modal;
use crate::new_worktree::NewWorktreeDialog;
use crate::delete_worktree::DeleteWorktreeDialog;
use crate::model::Pane;
use crate::place::{Key, Seat, WorktreeId};
use crate::projects::{DeleteWorktree, NewWorktreeIn};
use crate::visual::Drawn;
use crate::visual::lane::{Lane, Ran, Step};

/// RA-E-05: a worktree made in the other host's project with the New Worktree dialog, named the
/// step's marker: listed on the host, in its folder for worktrees.
pub fn made(lane: &mut Lane, step: &Step) -> Ran {
    let (member, project) = lane.on_project()?;
    let key = project_key(&lane.drawn, &project).ok_or("the project went")?;
    act(&mut lane.drawn, Box::new(NewWorktreeIn(key)))?;
    lane.until("the host's branches in New Worktree", |drawn| {
        Ok(drawn.cx.read(|cx| {
            modal::current::<NewWorktreeDialog>(cx).is_some_and(|dialog| dialog.read(cx).branches_read())
        }))
    })?;
    let dialog = lane.dialog()?;
    let name = step.marker();
    lane.type_in(dialog, &name)?;
    lane.picture("-named")?;
    lane.press_in(dialog, "enter")?;
    lane.until("the worktree listed", |drawn| {
        let error = drawn.cx.read(|cx| {
            let dialog = modal::current::<NewWorktreeDialog>(cx)?;
            dialog.read(cx).error().map(ToString::to_string)
        });
        match error {
            Some(error) => Err(format!("New Worktree said: {error}")),
            None => Ok(worktree_named(drawn, &project, &name).is_some()),
        }
    })?;
    let (_, at) = worktree_named(&lane.drawn, &project, &name).ok_or("the worktree went")?;
    let folder = lane.drawn.cx.read(|cx| {
        crate::workspace_service::facts(&member, cx).map(|facts| facts.worktrees_dir.clone())
    });
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    lane.saw(format!("made at: {}", at.path.display()));
    let folder = folder.ok_or("the host didn't say its folder for worktrees")?;
    lane.saw(format!("the host's folder for worktrees: {}", folder.display()));
    lane.expect(at.path.starts_with(&folder), "the worktree in the host's folder for worktrees")?;
    Ok(format!("{name} listed on {}, at {}", lane.plan.host, at.path.display()))
}

/// The key of the project its host knows by its main checkout at `project`.
fn project_key(drawn: &Drawn, project: &Seat) -> Option<Key> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        Some(workspace.projects[workspace.project_at(project)?].key.clone())
    })
}

/// The worktree of `project` whose folder is called `name`, once the host lists it: its id,
/// and where it is.
fn worktree_named(drawn: &Drawn, project: &Seat, name: &str) -> Option<(WorktreeId, Seat)> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let at = workspace.project_at(project)?;
        (workspace.projects[at].branches.iter())
            .filter(|unit| !unit.is_main())
            .find(|unit| unit.worktree.path.file_name().is_some_and(|file| file == name))
            .map(|unit| (unit.id.clone(), unit.seat()))
    })
}

/// RA-E-06: the worktree RA-E-05 made, named its marker in the plan, deleted with a terminal
/// running in it: the question names the terminal, and once confirmed both are gone.
pub fn deleted(lane: &mut Lane, step: &Step) -> Ran {
    let member = lane.member()?;
    let project = lane.project_on(member)?;
    let name = step.marker();
    let (id, at) = worktree_named(&lane.drawn, &project, &name)
        .ok_or_else(|| format!("no worktree named {name} on {}", lane.plan.host))?;
    let selected = lane.drawn.select(&project, &at.path);
    lane.expect(selected, format!("{name} selected"))?;
    open_terminal(lane)?;
    start_long(lane, &name)?;
    act(&mut lane.drawn, Box::new(DeleteWorktree(id)))?;
    lane.until("the question naming what runs there", |drawn| {
        Ok(drawn.cx.read(|cx| {
            modal::current::<DeleteWorktreeDialog>(cx)
                .is_some_and(|dialog| !dialog.read(cx).named_terminals().is_empty())
        }))
    })?;
    let named: Vec<String> = lane.drawn.cx.read(|cx| {
        modal::current::<DeleteWorktreeDialog>(cx).map_or_else(Vec::new, |dialog| {
            (dialog.read(cx).named_terminals().iter()).map(ToString::to_string).collect()
        })
    });
    lane.saw_all("the question names", &named);
    lane.picture("-asked")?;
    let dialog = lane.dialog()?;
    lane.click_noted(dialog, "button-delete-worktree-confirm")?;
    lane.until("the worktree and its terminal gone", |drawn| {
        let open = drawn.cx.read(modal::current::<DeleteWorktreeDialog>).is_some();
        Ok(!open && worktree_named(drawn, &project, &name).is_none())
    })?;
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    let tabs = lane.drawn.panes_in(&at, Pane::terminal);
    lane.expect(tabs.is_empty(), "no terminal tab left in it")?;
    Ok(format!("the question named {}; {name} and its terminal gone", named.join(", ")))
}
