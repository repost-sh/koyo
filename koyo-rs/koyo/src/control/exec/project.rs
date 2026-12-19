//! Projects in the sidebar: listed, added by a folder in their repository, selected, taken
//! out and reordered.

use std::path::Path;

use gpui_kit::{App, AsyncApp};
use koyo_app_api::ControlError;
use koyo_app_api::ops::project::{
    ProjectAddInput, ProjectListOutput, ProjectMoveInput, ProjectOrder, ProjectOutput,
    ProjectRemoveOutput, SpaceInfo,
};

use super::super::{Caller, policy};
use crate::place::Key;
use crate::settings;
use crate::shell::Shell;
use super::{
    Exec, info, main_shell, select, try_update_shell, update_shell, window_closed,
};

/// Every project, with its worktrees, and the spaces.
pub(crate) fn list(cx: &mut App) -> Result<ProjectListOutput, ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let shell = shell.read(cx);
    let projects = (0..shell.shared.read(cx).workspace.projects.len())
        .filter_map(|at| info::project(shell, at, cx))
        .collect();
    let settings = settings::get(cx);
    let spaces = (settings.spaces.iter())
        .map(|space| SpaceInfo {
            id: space.id,
            name: space.name.clone(),
            projects: space.projects.iter().map(info::project_key).collect(),
        })
        .collect();
    Ok(ProjectListOutput {
        projects,
        spaces,
        shown_space: settings.shown_space_id(),
    })
}

/// Adds the repository the folder at `input`'s path is in, by its main checkout; a relative
/// path is the caller's working folder's, and refused from a caller with none. Selected when
/// `select` says, or as the person set what agents open to show.
pub(crate) fn add(
    caller: &Caller,
    input: &ProjectAddInput,
    cx: &mut App,
) -> Result<Exec<ProjectOutput>, ControlError> {
    let given = Path::new(&input.path);
    let folder = match &caller.cwd {
        Some(cwd) => cwd.join(given),
        None if given.is_absolute() => given.to_path_buf(),
        None => {
            return Err(ControlError::invalid_input(format!(
                "`path` is absolute from a caller with no working folder: {} isn't.",
                input.path
            )));
        }
    };
    let shown = policy::shows(input.select, cx);
    if !folder.is_dir() {
        return Err(ControlError::not_found(format!(
            "No folder is at {}.",
            folder.display()
        )));
    }
    let adding = update_shell(cx, |shell, _, cx| {
        (shell.shared).update(cx, |shared, cx| shared.add_project_at(folder, shown, cx))
    })?;
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        let key = adding.await.map_err(|message| {
            ControlError::invalid_input(format!("That folder isn't in a git repository: {message}"))
        })?;
        cx.update(|cx| project_output(&key, cx))
    })))
}

/// Selects the project `selector` names.
pub(crate) fn select(selector: &str, cx: &mut App) -> Result<ProjectOutput, ControlError> {
    let key = try_update_shell(cx, |shell, window, cx| {
        let key = shell.shared.update(cx, |shared, cx| {
            let at = select::project(&shared.workspace, selector)?;
            shared.workspace.show_project(at);
            cx.notify();
            Ok::<_, ControlError>(shared.workspace.projects[at].key.clone())
        })?;
        shell.follow_selection(window, cx);
        cx.notify();
        Ok(key)
    })?;
    project_output(&key, cx)
}

/// Takes the project `selector` names out of its host's projects, and so out of the sidebar;
/// its files stay.
pub(crate) fn remove(selector: &str, cx: &mut App) -> Result<Exec<ProjectRemoveOutput>, ControlError> {
    let (path, removing) = try_update_shell(cx, |shell, _, cx| {
        shell.shared.update(cx, |shared, cx| {
            let at = select::project(&shared.workspace, selector)?;
            let project = &shared.workspace.projects[at];
            let (key, path) = (project.key.clone(), info::project_path(project));
            let removing = shared.remove_project(&key, cx);
            Ok((path, removing))
        })
    })?;
    Ok(Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
        removing.await.map_err(ControlError::internal)?;
        cx.update(|cx| update_shell(cx, Shell::follow_selection))?;
        Ok(ProjectRemoveOutput { removed: path })
    })))
}

/// Moves the project `input` names to its place `to` in the sidebar, the last when past it.
pub(crate) fn move_to(input: &ProjectMoveInput, cx: &mut App) -> Result<ProjectOrder, ControlError> {
    let paths = try_update_shell(cx, |shell, _, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let from = select::project(&shared.workspace, &input.project)?;
            let workspace = &mut shared.workspace;
            let selected = workspace.project(by).map(|project| project.key.clone());
            let to = usize::try_from(input.to)
                .unwrap_or(usize::MAX)
                .min(workspace.projects.len() - 1);
            let project = workspace.projects.remove(from);
            workspace.projects.insert(to, project);
            let reselected = (selected.as_ref()).and_then(|id| workspace.project_index(id));
            workspace.select_project(reselected);
            shared.save_projects(cx);
            cx.notify();
            Ok(shared.workspace.local_paths())
        })
    })?;
    Ok(ProjectOrder {
        projects: paths
            .iter()
            .map(|path| path.display().to_string())
            .collect(),
    })
}

/// The project known by `key`, as the project operations answer it.
fn project_output(key: &Key, cx: &mut App) -> Result<ProjectOutput, ControlError> {
    let (_, shell) = main_shell(cx).ok_or_else(window_closed)?;
    let shell = shell.read(cx);
    let project = (shell.shared.read(cx).workspace.project_index(key))
        .and_then(|at| info::project(shell, at, cx))
        .ok_or_else(|| ControlError::not_found("The project isn't in the sidebar."))?;
    Ok(ProjectOutput { project })
}
