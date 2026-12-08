//! Deleting a worktree, as the dialog and app control both delete one, through the project's host
//! (`docs/remote.md` 7.2): its workspace service says first what deleting would lose and what
//! runs in it, and deleting is held to that; the host stops what runs in it and removes it in one
//! step, and the shell lists the project's worktrees again afterwards, whatever the host said.
//! Both name the worktree by its id, so a checkout made later in its folder isn't the one
//! deleted.

use gpui_kit::{App, Task, WeakEntity};
use koyo_workspace_control::{ClientError, Copies, Inspected, Loss, Removed};

use crate::blocking;
use crate::hosts::{Host, Hosts};
use crate::place::{Seat, WorktreeId};
use crate::projects::WorktreeRead;
use crate::shell::Shell;
use crate::workspace_service;

/// Asks the host of the project its host knows by its main checkout at `project`, off the main
/// thread, what deleting its worktree `worktree` would lose, and what runs in it.
pub(crate) fn inspect(
    project: Seat,
    worktree: WorktreeId,
    cx: &App,
) -> Task<Result<Inspected, String>> {
    let workspace = Hosts::global(cx).get(&project.host).and_then(Host::workspace);
    let Some(client) = workspace.cloned() else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    blocking::spawn(cx.background_executor(), move |_| {
        (client.inspect_worktree(&project.path, &worktree)).map_err(|error| error.to_string())
    })
}

/// Asks the host of the project its host knows by its main checkout at `project`, off the main
/// thread, which of the pool's other hosts hold a parked copy of its worktree `worktree`, which
/// deleting it deletes too, and which are offline, and lose theirs when they're back
/// (`docs/hosts.md` 6.5).
pub(crate) fn copies(project: Seat, worktree: WorktreeId, cx: &App) -> Task<Result<Copies, String>> {
    let workspace = Hosts::global(cx).get(&project.host).and_then(Host::workspace);
    let Some(client) = workspace.cloned() else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    blocking::spawn(cx.background_executor(), move |_| {
        (client.worktree_copies(&project.path, &worktree)).map_err(|error| error.to_string())
    })
}

/// Has the project's host stop what runs in the worktree `worktree` of the project `project`
/// and delete it, and its branch when `delete_branch`, as long as that loses no more than `loss`
/// said; `shell` lists the project's worktrees again whatever happened. Done with what the host
/// said: the worktree gone, or why it's still there.
pub(crate) fn delete(
    shell: WeakEntity<Shell>,
    project: Seat,
    worktree: WorktreeId,
    loss: Loss,
    delete_branch: bool,
    cx: &mut App,
) -> Task<Result<Removed, String>> {
    let workspace = Hosts::global(cx).get(&project.host).and_then(Host::workspace);
    let Some(client) = workspace.cloned() else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    let deleting = {
        let project = project.clone();
        blocking::spawn(cx.background_executor(), move |_| {
            let removed = client.remove_worktree(&project.path, &worktree, loss, delete_branch);
            let number = WorktreeRead::number();
            (removed, WorktreeRead::of(number, client.worktrees(&project.path)))
        })
    };
    cx.spawn(async move |cx| {
        let (removed, read) = deleting.await;
        shell
            .update(cx, |shell, cx| shell.show_worktrees_on(&project, read, cx))
            .ok();
        removed.map_err(|error: ClientError| error.to_string())
    })
}
