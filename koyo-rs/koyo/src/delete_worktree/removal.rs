//! Deleting a worktree, as the dialog and app control both delete one, through the project's host
//! (`docs/remote.md` 7.2): its workspace service says first what deleting would lose and what
//! runs in it, and deleting is held to that; the host stops what runs in it and removes it in one
//! step, and the shell lists the project's worktrees again afterwards, whatever the host said.
//! Both name the worktree by its id, so a checkout made later in its folder isn't the one
//! deleted.

use gpui_kit::{App, Task, WeakEntity};
use koyo_workspace_control::{ClientError, Code, Copies, Inspected, Loss, Removed};

use crate::blocking;
use crate::hosts::{Host, Hosts};
use crate::place::{Seat, WorktreeId};
use crate::projects::WorktreeRead;
use crate::shell::Shell;
use crate::workspace_service::{self, on_host};

/// Asks the host of the project its host knows by its main checkout at `project`, off the main
/// thread, what deleting its worktree `worktree` would lose, and what runs in it.
pub(crate) fn inspect(
    project: Seat,
    worktree: WorktreeId,
    cx: &App,
) -> Task<Result<Inspected, String>> {
    on_host(&project.host, cx, move |client| {
        client.inspect_worktree(&project.path, &worktree)
    })
}

/// Asks the host of the project its host knows by its main checkout at `project`, off the main
/// thread, which of the pool's other hosts hold a parked copy of its worktree `worktree`, which
/// deleting it deletes too, and which are offline, and lose theirs when they're back
/// (`docs/hosts.md` 6.5).
pub(crate) fn copies(project: Seat, worktree: WorktreeId, cx: &App) -> Task<Result<Copies, String>> {
    on_host(&project.host, cx, move |client| {
        client.worktree_copies(&project.path, &worktree)
    })
}

/// Has the project's host stop what runs in the worktree `worktree` of the project `project`
/// and delete it, and its branch when `delete_branch`, as long as that loses no more than `loss`
/// said; `shell` lists the project's worktrees again whatever happened. Done with what the host
/// said: the worktree gone, or why it's still there, in the window's words of its move while
/// one waits or is under way (`docs/hosts.md` 6.5).
pub(crate) fn delete(
    shell: WeakEntity<Shell>,
    project: Seat,
    worktree: WorktreeId,
    loss: Loss,
    delete_branch: bool,
    cx: &mut App,
) -> Task<Result<Removed, String>> {
    let workspace = Hosts::global(cx).get(&project.host).and_then(Host::workspace);
    let Some(session) = workspace.cloned() else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    let doomed = worktree.clone();
    let deleting = {
        let project = project.clone();
        blocking::spawn(cx.background_executor(), move |_| {
            let removed = (session.client())
                .and_then(|client| client.remove_worktree(&project.path, &worktree, loss, delete_branch));
            let number = WorktreeRead::number();
            let listed = session.client().and_then(|client| client.worktrees(&project.path));
            (removed, WorktreeRead::of(number, listed))
        })
    };
    cx.spawn(async move |cx| {
        let (removed, read) = deleting.await;
        shell
            .update(cx, |shell, cx| {
                shell.shared.update(cx, |shared, cx| {
                    shared.show_worktrees_on(&project, read, cx);
                    removed.map_err(|error| match error {
                        ClientError::Failed(failure) if failure.code == Code::Moving => {
                            shared.unremovable(&doomed, cx).unwrap_or(failure.message)
                        }
                        error => error.to_string(),
                    })
                })
            })
            .map_err(|error| error.to_string())?
    })
}
