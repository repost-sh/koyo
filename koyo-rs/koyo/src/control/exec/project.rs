//! Projects: added by a folder of this Mac's disk, and taken out as a whole, every host's part
//! with it, neither the window's alone, so each takes its app from the Mac its call was lent;
//! listed, selected and reordered in the sidebar (`sidebar`).

mod sidebar;

use std::path::PathBuf;

use gpui_kit::{App, AsyncApp};
use koyo_app_control::ControlError;
use koyo_app_control::ops::project::{ProjectAddInput, ProjectOutput, ProjectRemoveOutput};
use serde_json::Value;

use super::super::{Caller, Sight, policy};
use super::{Exec, output};
use crate::control::seen::{info, main_shell, resolve, try_update_shell, update_shell, window_closed};
use crate::place::Key;
use crate::shell::Shell;

pub(crate) use sidebar::{list, move_to, select};

/// Adds the repository the folder at `input`'s path is in, by its main checkout; a relative
/// path is the caller's working folder's. Selected when `select` says, or as the person set
/// what agents open to show.
pub(crate) fn add(
    caller: &Caller,
    input: &ProjectAddInput,
    cx: &mut App,
) -> Result<Exec, ControlError> {
    let folder = match &caller.cwd {
        Some(cwd) => cwd.join(&input.path),
        None => PathBuf::from(&input.path),
    };
    let shown = policy::shows(input.select, cx);
    if !folder.is_dir() {
        return Err(ControlError::not_found(format!(
            "No folder is at {}.",
            folder.display()
        )));
    }
    let adding = update_shell(cx, |shell, _, cx| shell.add_project_at(folder, shown, cx))?;
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        let key = adding.await.map_err(|message| {
            ControlError::invalid_input(format!("That folder isn't in a git repository: {message}"))
        })?;
        cx.update(|cx| project_output(&key, cx))
    })))
}

/// Takes the project `selector` names out of its host's projects, and so out of the sidebar;
/// its files stay.
pub(crate) fn remove(selector: &str, cx: &mut App) -> Result<Exec, ControlError> {
    let (path, removing) = try_update_shell(cx, |shell, _, cx| {
        let at = resolve::project(&shell.workspace, selector)?;
        let project = &shell.workspace.projects[at];
        let (key, path) = (project.key.clone(), info::project_path(project));
        let removing = shell.remove_project(&key, cx);
        Ok((path, removing))
    })?;
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        removing.await.map_err(ControlError::internal)?;
        cx.update(|cx| update_shell(cx, Shell::follow_selection))?;
        output(&ProjectRemoveOutput { removed: path })
    })))
}

/// The project known by `key`, as the project operations answer it.
fn project_output(key: &Key, cx: &mut App) -> Result<Value, ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let shell = shell.read(cx);
    let project = (shell.workspace.project_index(key))
        .and_then(|at| info::project(shell, at, &Sight::Whole))
        .ok_or_else(|| ControlError::not_found("The project isn't in the sidebar."))?;
    output(&ProjectOutput { project })
}
