//! This machine's workspace service as the carry-over tests have it name what a released build
//! kept: the project at [`APP`], with its main checkout and the worktree at [`FEAT`], and one no
//! file names, at [`OTHER`]; what it was asked is noted, to say a test asked only what it needed.
//! And the files a test writes as the builds before wrote them, and reads back.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use koyo_workspace_control::{Head, Key, Project, Worktree, WorktreeId};
use serde_json::{Value, json};

use super::Naming;

/// This machine's project's main checkout, and a worktree of it.
pub(crate) const APP: &str = "/work/app";
pub(crate) const FEAT: &str = "/work/app-feat";
/// A project of this machine's that no file names.
pub(crate) const OTHER: &str = "/work/other";
/// A project this machine's service doesn't list.
pub(crate) const GONE: &str = "/work/gone";

pub(crate) fn key() -> Key {
    Key::Remote {
        remote: "github.com/me/app".into(),
    }
}

pub(crate) fn id(name: &str) -> WorktreeId {
    WorktreeId(name.into())
}

/// A place on another host, as development builds of hosts wrote it.
pub(crate) fn elsewhere(path: &str) -> Value {
    json!({ "host": "4f2a", "path": path })
}

/// What the service was asked: `"projects"`, or a project's worktrees by its main checkout.
#[derive(Default)]
pub(crate) struct Asked(RefCell<Vec<String>>);

impl Asked {
    /// The service as it names [`APP`] and [`OTHER`], each ask noted here.
    pub(crate) fn naming(&self) -> Naming<'_> {
        let project = |path: &str, key: Key, name: &str| Project {
            path: path.into(),
            key,
            name: name.into(),
        };
        let other = Key::Minted { id: "other".into() };
        Naming::new(
            move || {
                self.0.borrow_mut().push("projects".into());
                vec![project(APP, key(), "app"), project(OTHER, other, "other")]
            },
            move |project: &Path| {
                self.0.borrow_mut().push(project.display().to_string());
                worktrees(project)
            },
        )
    }

    /// What it was asked, in order.
    pub(crate) fn asked(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

/// The worktrees the service lists of the project whose main checkout is `project`.
fn worktrees(project: &Path) -> Vec<Worktree> {
    let worktree = |name: &str, path: &str, main| Worktree {
        id: id(name),
        path: PathBuf::from(path),
        head: Head::Branch(name.into()),
        main,
        moves: 0,
        moving: None,
        container: None,
    };
    if project == Path::new(APP) {
        vec![worktree("main", APP, true), worktree("feat", FEAT, false)]
    } else {
        vec![worktree("other", OTHER, true)]
    }
}

/// Writes `value` to the file at `path`, as the builds before wrote it, making its folder first.
pub(crate) fn write_json(path: &Path, value: &Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

/// What the file at `path` holds.
pub(crate) fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}
