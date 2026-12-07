//! A place as the builds before named a project or a worktree by it, and what this machine's
//! workspace service names it now: what each kept file is carried over with, once, as the app
//! launches (`crate::shell::carry_over`, `docs/hosts.md` 3.2).

use std::path::{Path, PathBuf};

use koyo_workspace_control::{Project, Worktree};
use serde::Deserialize;

use super::{Key, WorktreeId};

/// A project's main checkout or a worktree's folder as the builds before wrote it: alone for one
/// on this machine, as released builds did; with its host for one on another, as only
/// development builds of hosts did.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Before {
    Here(PathBuf),
    #[expect(
        dead_code,
        reason = "a place on another host is told apart by its shape, and goes unread"
    )]
    On { host: String, path: PathBuf },
}

impl Before {
    /// Its folder, if it's on this machine.
    pub fn here(&self) -> Option<&Path> {
        match self {
            Before::Here(path) => Some(path),
            Before::On { .. } => None,
        }
    }
}

/// What this machine's workspace service calls its projects and their worktrees.
#[derive(Debug, Default)]
pub struct Names {
    projects: Vec<(Project, Vec<Worktree>)>,
}

impl Names {
    /// The service's `projects`, each with its worktrees as it lists them.
    pub fn new(projects: Vec<(Project, Vec<Worktree>)>) -> Self {
        Names { projects }
    }

    /// The project whose main checkout on this machine `before` names, with its worktrees; none
    /// for a place on another host, or one the service doesn't list.
    pub fn project(&self, before: &Before) -> Option<(&Project, &[Worktree])> {
        let path = before.here()?;
        (self.projects.iter())
            .find(|(project, _)| project.path == path)
            .map(|(project, worktrees)| (project, worktrees.as_slice()))
    }

    /// The key of the project whose main checkout on this machine `before` names.
    pub fn key(&self, before: &Before) -> Option<&Key> {
        self.project(before).map(|(project, _)| &project.key)
    }

    /// The worktree checked out on this machine where `before` names, and its project's key;
    /// none for a place on another host, or one the service doesn't list.
    pub fn worktree(&self, before: &Before) -> Option<(&WorktreeId, &Key)> {
        let path = before.here()?;
        self.projects.iter().find_map(|(project, worktrees)| {
            let worktree = worktrees.iter().find(|worktree| worktree.path == path)?;
            Some((&worktree.id, &project.key))
        })
    }

    /// The id of the worktree checked out on this machine where `before` names.
    pub fn id(&self, before: &Before) -> Option<&WorktreeId> {
        self.worktree(before).map(|(id, _)| id)
    }
}

/// The names, asked of the service the first time a kept file needs them, and only then: a
/// launch whose files are all carried over already never asks.
pub struct Naming<'a> {
    ask: Option<Box<dyn FnOnce() -> Names + 'a>>,
    names: Names,
}

impl<'a> Naming<'a> {
    /// Names that `ask` gives, once they're needed.
    pub fn new(ask: impl FnOnce() -> Names + 'a) -> Self {
        Naming {
            ask: Some(Box::new(ask)),
            names: Names::default(),
        }
    }

    /// The names, asked for now if they weren't yet.
    pub fn names(&mut self) -> &Names {
        if let Some(ask) = self.ask.take() {
            self.names = ask();
        }
        &self.names
    }
}
