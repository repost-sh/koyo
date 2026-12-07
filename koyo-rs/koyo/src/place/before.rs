//! A place as the builds before named a project or a worktree by it, and what this machine's
//! workspace service names it now: what each kept file is carried over with, once, as the module
//! it's of reads it as the app launches (`kept_file::read_carrying`, `docs/hosts.md` 3.2). The
//! service is asked only what a file in the form before needs, and only then: its projects once
//! a file names one, and a project's worktrees once a file names a worktree of it.

use std::cell::{LazyCell, RefCell, RefMut};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use koyo_workspace_control::{Project, Worktree};
use serde::Deserialize;
use serde_json::Value;

use super::{Key, WorktreeId};

#[cfg(test)]
pub(crate) mod stand_in;

/// A project's main checkout or a worktree's folder as the builds before wrote it: alone for one
/// on this machine, as released builds did; with its host for one on another, as only
/// development builds of hosts did. Its shape tells it from a key or an id, which name a project
/// or a worktree now.
#[derive(Deserialize)]
#[serde(untagged)]
enum Before {
    Here(PathBuf),
    #[expect(
        dead_code,
        reason = "a place on another host is told apart by its shape, and goes unread"
    )]
    On { host: String, path: PathBuf },
}

/// Whether `value` names a project as the builds before did, by its main checkout, on this
/// machine or another host, rather than by its key.
pub fn names_before(value: &Value) -> bool {
    Before::deserialize(value).is_ok()
}

/// The folder on this machine that `value` names as the builds before did; none for one on
/// another host, which this machine's service can't name.
pub fn here(value: &Value) -> Option<PathBuf> {
    match Before::deserialize(value).ok()? {
        Before::Here(path) => Some(path),
        Before::On { .. } => None,
    }
}

/// How this machine's service is asked for its projects.
type AskProjects<'a> = Box<dyn FnOnce() -> Vec<Project> + 'a>;
/// How it's asked for a project's worktrees, by the project's main checkout.
type AskWorktrees<'a> = Box<dyn Fn(&Path) -> Vec<Worktree> + 'a>;

/// What this machine's workspace service names its projects and their worktrees, each asked the
/// first time a kept file needs it: a launch whose files are all carried over already asks
/// nothing.
pub struct Naming<'a> {
    projects: LazyCell<Vec<Project>, AskProjects<'a>>,
    ask_worktrees: AskWorktrees<'a>,
    /// Each project's worktrees asked for so far, by its main checkout.
    worktrees: RefCell<HashMap<PathBuf, Vec<Worktree>>>,
}

impl Default for Naming<'_> {
    /// What names nothing: a launch with no service of this machine's to ask, as a test's or a
    /// visual check's.
    fn default() -> Self {
        Naming::new(Vec::new, |_| Vec::new())
    }
}

impl<'a> Naming<'a> {
    /// What `projects` lists and `worktrees` lists of a project, by its main checkout, each
    /// asked once it's needed.
    pub fn new(
        projects: impl FnOnce() -> Vec<Project> + 'a,
        worktrees: impl Fn(&Path) -> Vec<Worktree> + 'a,
    ) -> Self {
        Naming {
            projects: LazyCell::new(Box::new(projects)),
            ask_worktrees: Box::new(worktrees),
            worktrees: RefCell::default(),
        }
    }

    /// The project whose main checkout on this machine is `path`.
    pub fn project(&self, path: &Path) -> Option<&Project> {
        self.projects.iter().find(|project| project.path == path)
    }

    /// The key of the project whose main checkout on this machine is `path`.
    pub fn key(&self, path: &Path) -> Option<&Key> {
        self.project(path).map(|project| &project.key)
    }

    /// The worktrees of the project whose main checkout on this machine is `project`.
    pub fn worktrees(&self, project: &Path) -> Vec<Worktree> {
        self.project(project)
            .map(|_| self.listed(project).clone())
            .unwrap_or_default()
    }

    /// The id of the worktree checked out at `path` on this machine, a worktree of one of the
    /// projects whose main checkouts are `projects`.
    pub fn id(&self, path: &Path, projects: &[PathBuf]) -> Option<WorktreeId> {
        let mut projects = projects.iter().filter(|project| self.project(project).is_some());
        projects.find_map(|project| self.id_in(project, path))
    }

    /// The id of the worktree checked out at `path` on this machine, of whichever project: looked
    /// for among the projects whose worktrees were asked for already, then among the others',
    /// one project at a time, until it's found.
    pub fn id_anywhere(&self, path: &Path) -> Option<WorktreeId> {
        let asked: Vec<PathBuf> = self.worktrees.borrow().keys().cloned().collect();
        let others: Vec<PathBuf> = (self.projects.iter())
            .map(|project| project.path.clone())
            .filter(|project| !asked.contains(project))
            .collect();
        (asked.iter().chain(&others)).find_map(|project| self.id_in(project, path))
    }

    /// The key, as JSON, of the project `value` names as the builds before did; none for one on
    /// another host, or one this machine's service doesn't list.
    pub fn key_of(&self, value: &Value) -> Option<Value> {
        serde_json::to_value(self.key(&here(value)?)?).ok()
    }

    /// The id, as JSON, of the worktree `value` names as the builds before did, a worktree of one
    /// of the projects whose main checkouts are `projects`; none for one on another host, or one
    /// this machine's service doesn't list.
    pub fn id_of(&self, value: &Value, projects: &[PathBuf]) -> Option<Value> {
        serde_json::to_value(self.id(&here(value)?, projects)?).ok()
    }

    /// The id of the worktree checked out at `path`, of the project whose main checkout is
    /// `project`.
    fn id_in(&self, project: &Path, path: &Path) -> Option<WorktreeId> {
        let listed = self.listed(project);
        let worktree = listed.iter().find(|worktree| worktree.path == path)?;
        Some(worktree.id.clone())
    }

    /// The worktrees of the project whose main checkout is `project`, asked for the first time
    /// they're needed.
    fn listed(&self, project: &Path) -> RefMut<'_, Vec<Worktree>> {
        RefMut::map(self.worktrees.borrow_mut(), |worktrees| {
            (worktrees.entry(project.to_path_buf()))
                .or_insert_with(|| (self.ask_worktrees)(project))
        })
    }
}
