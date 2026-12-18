//! Making a worktree, as the New Worktree dialog and app control both make one, through the
//! project's host (`docs/remote.md` 7.2): what new worktrees of a project start from, and the
//! folder the host puts them in, asked of its workspace service off the main thread; the request
//! a name and a branch make, named under the branch prefix; then the host makes it in that
//! folder, and the new checkout is shown in the window. Made on another host of the pool, the
//! base is still read on the project's, which sends its commits to the host that makes it, and
//! that host makes the project's repository first if it has none (`docs/hosts.md` 6.4). The
//! worktree an agent sets a project's environment up in is made on a server the same way
//! (`set_up_on`, `docs/cloud.md` 4.2).

use std::path::PathBuf;

use gpui_kit::{AnyWindowHandle, App, Task, WeakEntity};
use koyo_git::{NewWorktree, Ref, Start, Worktree};
use koyo_workspace_control::{ClientError, Prefix};

use super::set_up_environment::SetUp;
use crate::blocking;
use crate::hosts::{Host, Hosts};
use crate::place::{HostId, Key, Seat, WorktreeId};
use crate::projects::WorktreeRead;
use crate::settings::{self, BranchPrefix};
use crate::shell::Shell;
use crate::workspace_service::{self, wire};

/// What the host says new worktrees of a project start from, and where it puts them.
pub(crate) struct Bases {
    /// What new branches go under, if anything.
    pub prefix: Option<String>,
    /// Newest first.
    pub branches: Vec<Ref>,
    /// The branch new work starts from unless another is picked.
    pub default: Option<Ref>,
    /// Those of `branches` whose tip has a project's environment, `.koyo/`, which a worktree in
    /// Cloud is made from (`docs/cloud.md` 3.5).
    pub environments: Vec<Ref>,
    /// The folder the host makes this project's worktrees in.
    pub folder: PathBuf,
}

/// Asks the host of the project whose main checkout is `project` what new worktrees of it start
/// from, the prefix taken as the person set it, and the folder it puts them in. Done with what it
/// said, or with why it couldn't.
pub(crate) fn read_branches(project: Seat, cx: &mut App) -> Task<Result<Bases, String>> {
    let Some(session) = Hosts::global(cx).get(&project.host).and_then(Host::workspace).cloned()
    else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    let prefix = prefix(&settings::get(cx).branch_prefix);
    let asking = blocking::spawn(cx.background_executor(), move |_| {
        session.client()?.branches(&project.path, prefix)
    });
    cx.spawn(async move |_| {
        let bases = asking.await.map_err(|error| error.to_string())?;
        Ok(Bases {
            prefix: bases.prefix,
            branches: bases.branches.into_iter().map(wire::git_ref).collect(),
            default: bases.default.map(wire::git_ref),
            environments: bases.environments.into_iter().map(wire::git_ref).collect(),
            folder: bases.folder,
        })
    })
}

/// The prefix the person set, as the host takes it.
fn prefix(prefix: &BranchPrefix) -> Prefix {
    match prefix {
        BranchPrefix::GitHubUser => Prefix::GithubUser,
        BranchPrefix::Custom(prefix) => Prefix::Custom {
            prefix: prefix.clone(),
        },
        BranchPrefix::None => Prefix::None,
    }
}

/// The request for a worktree called `name`, which the host makes in the folder `folder`: a new
/// branch from `branch` under `prefix`, or `branch` itself when `existing`.
pub(crate) fn request(
    name: String,
    branch: Ref,
    existing: bool,
    prefix: Option<String>,
    folder: PathBuf,
) -> NewWorktree {
    let start = if existing {
        Start::Existing(branch)
    } else {
        Start::NewBranch {
            base: branch,
            prefix,
        }
    };
    NewWorktree {
        name,
        start,
        parent: folder,
    }
}

/// Has the host of `project`, the project's main checkout there, make the worktree `request`
/// asks for, then shows it in `shell`: selected with a chat open on it, once it runs, when
/// `select`, else only listed. Done with the new checkout, or with why it wasn't made.
pub(crate) fn create(
    shell: WeakEntity<Shell>,
    project: Seat,
    request: NewWorktree,
    select: bool,
    cx: &mut App,
) -> Task<Result<Worktree, String>> {
    let workspace = Hosts::global(cx).get(&project.host).and_then(Host::workspace);
    let Some(session) = workspace.cloned() else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    let creating = {
        let project = project.clone();
        blocking::spawn(cx.background_executor(), move |_| {
            let client = session.client()?;
            let start = wire::start(request.start);
            let worktree = client.create_worktree(&project.path, &request.name, start)?;
            let number = WorktreeRead::number();
            let listed = client.worktrees(&project.path);
            Ok::<_, ClientError>((worktree, WorktreeRead::of(number, listed)))
        })
    };
    cx.spawn(async move |cx| {
        let (worktree, read) = creating.await.map_err(|error| error.to_string())?;
        let made = wire::worktree(worktree);
        shell
            .update(cx, |shell, cx| show(shell, &project, &made.id, read, select, cx))
            .ok();
        Ok(made.worktree)
    })
}

/// Has the host `on` make the worktree `request` asks for of the project known by `key`, its
/// base read on the host of `project`, the project's main checkout there, which sends `on` the
/// base's commits first with `files`, ignored files of that checkout (`docs/cloud.md` C7); then
/// follows the project's worktrees on `on`, a project of its maybe only now, and shows it in
/// `shell` from what that answered, selected with a chat open on it once it runs. Done with the
/// new checkout, or with why it wasn't made.
pub(crate) fn create_on(
    shell: WeakEntity<Shell>,
    (key, project): (Key, Seat),
    (on, files): (HostId, Vec<String>),
    request: NewWorktree,
    cx: &mut App,
) -> Task<Result<Worktree, String>> {
    let hosts = Hosts::global(cx);
    let session = hosts.get(&on).and_then(Host::workspace).cloned();
    let (Some(session), Some(from)) = (session, hosts.key_of(&project.host)) else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    let creating = blocking::spawn(cx.background_executor(), move |_| {
        let start = wire::start(request.start);
        let created = (session.client())?.create_worktree_from(&key, &request.name, start, from, files)?;
        let number = WorktreeRead::number();
        let followed = session.follow_worktrees(&created.project.path);
        Ok::<_, ClientError>((created, WorktreeRead::of(number, followed)))
    });
    cx.spawn(async move |cx| {
        let (created, read) = creating.await.map_err(|error| error.to_string())?;
        let made = wire::worktree(created.worktree);
        let seat = Seat {
            host: on,
            path: created.project.path,
        };
        let name = created.project.name.into();
        shell
            .update(cx, |shell, cx| {
                shell.shared.update(cx, |shared, _| {
                    (shared.workspace).hold_project(&created.project.key, name, seat.clone());
                });
                show(shell, &seat, &made.id, read, true, cx);
            })
            .ok();
        Ok(made.worktree)
    })
}

/// Has the server of `setting_up` make the worktree an agent sets the project's environment up
/// in, on `koyo/environment` from its base, read on the host of its main checkout, which sends
/// the server the base's commits first with its files (`docs/cloud.md` 4.2); then follows the
/// project's worktrees on the server and shows it in `shell` from what that answered, with its
/// Environment panel, its chat told `first` once its container runs and `over` hearing if that
/// chat couldn't be started. Done once it's made, or with why it wasn't.
pub(crate) fn set_up_on(
    shell: WeakEntity<Shell>,
    setting_up: &SetUp,
    (first, over): (String, AnyWindowHandle),
    cx: &mut App,
) -> Task<Result<(), String>> {
    let (on, hosts) = (setting_up.server.0, Hosts::global(cx));
    let session = hosts.get(&on).and_then(Host::workspace).cloned();
    let (Some(session), Some(from)) = (session, hosts.key_of(&setting_up.main.host)) else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    let (key, files) = (setting_up.key.clone(), setting_up.files.clone());
    let base = wire::wire_ref(setting_up.base.clone());
    let setting = blocking::spawn(cx.background_executor(), move |_| {
        let created = (session.client())?.set_up_environment(&key, base, from, files)?;
        let number = WorktreeRead::number();
        let followed = session.follow_worktrees(&created.project.path);
        Ok::<_, ClientError>((created, WorktreeRead::of(number, followed)))
    });
    cx.spawn(async move |cx| {
        let (created, read) = setting.await.map_err(|error| error.to_string())?;
        let made = wire::worktree(created.worktree);
        let seat = Seat {
            host: on,
            path: created.project.path,
        };
        let name = created.project.name.into();
        shell
            .update(cx, |shell, cx| {
                shell.shared.update(cx, |shared, _| {
                    (shared.workspace).hold_project(&created.project.key, name, seat.clone());
                });
                shell.show_set_up((&seat, &made.id), read, first, over, cx);
            })
            .ok();
        Ok(())
    })
}

fn show(
    shell: &mut Shell,
    project: &Seat,
    made: &WorktreeId,
    read: WorktreeRead,
    select: bool,
    cx: &mut gpui_kit::Context<Shell>,
) {
    if select {
        shell.show_new_worktree(project, made, read, cx);
    } else {
        (shell.shared).update(cx, |shared, cx| shared.show_worktrees_on(project, read, cx));
    }
}
