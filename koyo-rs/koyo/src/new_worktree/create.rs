//! Making a worktree, as the New Worktree dialog and app control both make one, through the
//! project's host (`docs/remote.md` 7.2): what new worktrees of a project start from, and the
//! folder the host puts them in, asked of its workspace service off the main thread; the request
//! a name and a branch make, named under the branch prefix; then the host makes it in that
//! folder, and the new checkout is shown in the window.

use std::path::{Path, PathBuf};

use gpui_kit::{App, Task, WeakEntity};
use koyo_git::{NewWorktree, Ref, Start, Worktree};
use koyo_workspace_control::{ClientError, Prefix};

use crate::blocking;
use crate::hosts::{Host, Hosts};
use crate::place::WorktreeId;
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
    /// The folder the host makes this project's worktrees in.
    pub folder: PathBuf,
}

/// Asks the host of the project whose main checkout is `project` what new worktrees of it,
/// called `name`, start from, the prefix taken as the person set it, and the folder it puts
/// them in. Done with what it said, or with why it couldn't.
pub(crate) fn read_branches(
    project: WorktreeId,
    name: &str,
    cx: &mut App,
) -> Task<Result<Bases, String>> {
    let host = project.host;
    let Some(client) = Hosts::global(cx).get(&host).and_then(Host::workspace).cloned() else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    let prefix = prefix(&settings::get(cx).branch_prefix);
    let asking = blocking::spawn(cx.background_executor(), move |_| {
        let bases = client.branches(&project.path, prefix)?;
        Ok::<_, ClientError>((bases, client.facts()?))
    });
    let name = name.to_owned();
    cx.spawn(async move |cx| {
        let (bases, facts) = asking.await.map_err(|error| error.to_string())?;
        let folder = facts.worktrees_dir.join(&name);
        cx.update(|cx| workspace_service::told_facts(host, facts, cx));
        Ok(Bases {
            prefix: bases.prefix,
            branches: bases.branches.into_iter().map(wire::git_ref).collect(),
            default: bases.default.map(wire::git_ref),
            folder,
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

/// Has this machine's host make the worktree `request` asks for of the project whose main
/// checkout is `project`, then shows it in `shell`: selected with a chat open on it when
/// `select`, else only listed. Done with the new checkout, or with why it wasn't made.
pub(crate) fn create(
    shell: WeakEntity<Shell>,
    project: WorktreeId,
    request: NewWorktree,
    select: bool,
    cx: &mut App,
) -> Task<Result<Worktree, String>> {
    let workspace = Hosts::global(cx).get(&project.host).and_then(Host::workspace);
    let Some(client) = workspace.cloned() else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    let creating = {
        let project = project.clone();
        blocking::spawn(cx.background_executor(), move |_| {
            let start = wire::start(request.start);
            let worktree = client.create_worktree(&project.path, &request.name, start)?;
            let number = WorktreeRead::number();
            let listed = client.worktrees(&project.path);
            Ok::<_, ClientError>((worktree, WorktreeRead::of(number, listed)))
        })
    };
    cx.spawn(async move |cx| {
        let (worktree, read) = creating.await.map_err(|error| error.to_string())?;
        let worktree = wire::worktree(worktree);
        shell
            .update(cx, |shell, cx| show(shell, &project, &worktree.path, read, select, cx))
            .ok();
        Ok(worktree)
    })
}

fn show(
    shell: &mut Shell,
    project: &WorktreeId,
    made: &Path,
    read: WorktreeRead,
    select: bool,
    cx: &mut gpui_kit::Context<Shell>,
) {
    if select {
        shell.show_new_worktree(project, made, read, cx);
    } else {
        shell.show_worktrees_on(project, read, cx);
    }
}
