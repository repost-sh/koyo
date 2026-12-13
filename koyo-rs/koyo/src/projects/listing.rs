//! Asking git for each project's worktrees, off the main thread: on launch, whenever the window
//! comes back to the front, and after the app changes a project's worktrees itself; and taking
//! what it lists into the workspace, in the order the person put the worktrees in, the window,
//! its terminals and its chats coming back where their checkouts are listed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use gpui_kit::{AppContext as _, Context, SharedString};
use koyo_git::{Repo, Worktree};

use crate::settings;
use crate::shell::Shared;

/// What git listed as a project's worktrees, numbered in the order the listings started.
pub struct WorktreeRead {
    number: u64,
    worktrees: koyo_git::Result<Vec<Worktree>>,
    /// The GitHub user the person's own branches are prefixed with there, if one's known.
    user: Option<String>,
}

/// Lists the worktrees of the project whose main checkout is at `path`. Call it off the main
/// thread.
pub fn read_worktrees(path: &Path) -> WorktreeRead {
    static STARTED: AtomicU64 = AtomicU64::new(0);
    let number = STARTED.fetch_add(1, Ordering::Relaxed) + 1;
    let repo = Repo::open(path);
    WorktreeRead {
        number,
        user: repo.as_ref().ok().and_then(user_prefix),
        worktrees: repo.and_then(|repo| repo.worktrees()),
    }
}

/// The GitHub user the person's own branches are prefixed with in `repo`, as a new worktree's
/// are (`BranchPrefix::GitHubUser`): looked up once a run, as git's config and the GitHub CLI's
/// it comes from hardly change, and asking them takes a few programs each time. Repositories
/// looked up at once don't wait on each other.
pub(crate) fn user_prefix(repo: &Repo) -> Option<String> {
    static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Option<String>>>> = LazyLock::new(Mutex::default);
    if let Some(user) = KNOWN.lock().ok()?.get(repo.path()) {
        return user.clone();
    }
    let user = repo.user_branch_prefix();
    KNOWN
        .lock()
        .ok()?
        .insert(repo.path().to_owned(), user.clone());
    user
}

impl Shared {
    /// Asks git for every project's worktrees again.
    pub fn reload_projects(&mut self, cx: &mut Context<Self>) {
        for path in self.workspace.paths() {
            self.reload_project(path, cx);
        }
    }

    /// Asks git for the worktrees of the project at `path` again.
    pub fn reload_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn({
                    let path = path.clone();
                    async move { read_worktrees(&path) }
                })
                .await;
            this.update(cx, |this, cx| this.show_worktrees(&path, read, cx))
                .ok();
        })
        .detach();
    }

    /// Puts what git reported for the project at `path` in the sidebar, unless the project
    /// was removed while git was busy or a listing that started later is already shown; one
    /// of what the sidebar shows already changes nothing, and the window builds nothing.
    pub fn show_worktrees(&mut self, path: &Path, read: WorktreeRead, cx: &mut Context<Self>) {
        let Some(project) = self.workspace.project_index(path) else {
            return;
        };
        let shown = &mut self.workspace.projects[project].read;
        if read.number <= *shown {
            return;
        }
        *shown = read.number;
        match read.worktrees {
            Ok(worktrees) => {
                let user = read.user.map(SharedString::from);
                let known = &mut self.workspace.projects[project].user;
                let user_changed = std::mem::replace(known, user) != *known;
                if !self.set_worktrees(project, worktrees, cx) && !user_changed {
                    return;
                }
                self.worktrees_listed(cx);
            }
            Err(error) => self.workspace.set_error(project, error.message),
        }
        cx.notify();
    }

    /// Follows the worktrees git lists now: the history learns which project each checkout is
    /// of, and the window, its terminals and its chats come back where their checkouts are
    /// listed.
    pub(crate) fn worktrees_listed(&mut self, cx: &mut Context<Self>) {
        let checkouts: Vec<(PathBuf, PathBuf)> = (self.workspace.projects.iter())
            .flat_map(|project| {
                let main = &project.path;
                project
                    .branches
                    .iter()
                    .map(|unit| (unit.worktree.path.clone(), main.clone()))
            })
            .collect();
        crate::history::know_checkouts(checkouts, cx);
        self.restore_window(cx);
        self.restore_terminals(cx);
        self.follow_chats(cx);
    }

    /// Takes what git now reports as the worktrees of the project at `project`, in the order
    /// the person put them in, and forgets the order and folding of those it no longer lists.
    /// Returns whether the project shows anything new.
    pub(super) fn set_worktrees(
        &mut self,
        project: usize,
        worktrees: Vec<Worktree>,
        cx: &mut Context<Self>,
    ) -> bool {
        let path = &self.workspace.projects[project].path;
        let order = settings::get(cx).worktree_order(path);
        let changed = self.workspace.set_worktrees(project, worktrees, order);
        let project = &self.workspace.projects[project];
        let listed = project.worktree_paths();
        if settings::get(cx).keeps_gone_worktrees(&project.path, &listed) {
            let path = project.path.clone();
            settings::update(cx, |settings| settings.keep_worktrees(&path, &listed));
        }
        changed
    }
}
