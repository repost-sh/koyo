//! Where the workspace service keeps its files, which its clients need to find it: under the
//! app's data folder, `~/Library/Application Support/codes.koyo.desktop/workspace/` on macOS, or
//! wherever `KOYO_DATA_DIR` points, as the other daemons' are.

use std::path::{Path, PathBuf};

use koyo_daemon::DaemonDir;

/// The service's folder and the files in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceDir {
    root: PathBuf,
}

impl WorkspaceDir {
    /// The folder the environment points to, or the platform's; `None` when the platform has
    /// no data directory for this user.
    pub fn from_env() -> Option<WorkspaceDir> {
        Some(WorkspaceDir::at(koyo_daemon::data_dir()?.join("workspace")))
    }

    pub fn at(root: impl Into<PathBuf>) -> WorkspaceDir {
        WorkspaceDir { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The files every daemon of the app's keeps: its socket, its locks and its log.
    pub fn daemon(&self) -> DaemonDir {
        DaemonDir::new(&self.root, "workspace")
    }

    /// The socket clients reach the service on, mode 0600.
    pub fn socket(&self) -> PathBuf {
        self.daemon().socket()
    }

    pub fn log(&self) -> PathBuf {
        self.daemon().log()
    }

    /// The host's projects, by their main checkouts, in order: JSON.
    pub fn projects(&self) -> PathBuf {
        self.root.join("projects.json")
    }

    /// The host's own settings, the folder new worktrees go in: JSON.
    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    /// The moves of worktrees from and to this host that aren't settled yet: JSON.
    pub fn moves(&self) -> PathBuf {
        self.root.join("moves.json")
    }

    /// The repositories with no checkout the service makes for projects a worktree first brings
    /// to the host (`docs/hosts.md` 3.3), each in a folder of its own.
    pub fn repositories(&self) -> PathBuf {
        self.root.join("repositories")
    }

    /// The worktrees removed here whose parked copies the pool's other hosts are still to be
    /// told to remove (`docs/hosts.md` 6.5): JSON.
    pub fn removals(&self) -> PathBuf {
        self.root.join("removals.json")
    }

    /// The worktrees in containers being made on the host, each until its container runs
    /// (`docs/cloud.md` 3.5): JSON.
    pub fn makings(&self) -> PathBuf {
        self.root.join("makings.json")
    }

    /// How long each step of each project's makings and saves took the last times
    /// (`docs/cloud.md` 6.1, 6.3): JSON.
    pub fn timings(&self) -> PathBuf {
        self.root.join("timings.json")
    }

    /// The repositories of each making's own, `<worktree>.git`, which the ignored files a new
    /// worktree takes along are fetched into, and never shared into a container (`docs/cloud.md`
    /// 3.5).
    pub fn making_repositories(&self) -> PathBuf {
        self.root.join("makings")
    }
}
