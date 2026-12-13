//! Where the daemon keeps its files, which its clients need to find it: under the app's data
//! folder, `~/Library/Application Support/codes.koyo.desktop/term/` on macOS, or wherever
//! `KOYO_DATA_DIR` points, as the app's settings do. `docs/terminals.md` 5.1.

use std::path::{Path, PathBuf};

use koyo_daemon::DaemonDir;

use crate::terminal::Handle;

/// The daemon's folder and the files in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermDir {
    root: PathBuf,
}

impl TermDir {
    /// The folder the environment points to, or the platform's; `None` when the platform
    /// has no data directory for this user.
    pub fn from_env() -> Option<TermDir> {
        Some(TermDir::at(koyo_daemon::data_dir()?.join("term")))
    }

    pub fn at(root: impl Into<PathBuf>) -> TermDir {
        TermDir { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The data folder this one is in, which the daemon's own `koyo` runs a chat's CLI on;
    /// `None` for a folder at the root of the file system, which is in none.
    pub fn data_dir(&self) -> Option<&Path> {
        self.root.parent()
    }

    /// The files every daemon of the app's keeps: its socket, its locks and its log.
    pub fn daemon(&self) -> DaemonDir {
        DaemonDir::new(&self.root, "daemon")
    }

    /// The socket, mode 0600, only trusted while `lock` is held by a daemon.
    pub fn socket(&self) -> PathBuf {
        self.daemon().socket()
    }

    /// The socket a worktree's container reaches the daemon through, by the agent host's pipe,
    /// mode 0600 beside the daemon's own: whoever connects there is held to the one worktree the
    /// agent host's first line names, as an agent, and the gateway never forwards it.
    pub fn contained(&self) -> PathBuf {
        self.root.join("contained.sock")
    }

    /// The daemon's single-instance lock, holding its pid.
    pub fn lock(&self) -> PathBuf {
        self.daemon().lock()
    }

    /// Serializes clients that may each start a daemon, so only one does.
    pub fn start_lock(&self) -> PathBuf {
        self.daemon().start_lock()
    }

    /// The running daemon's protocol and build, for clients that can't connect yet.
    pub fn version(&self) -> PathBuf {
        self.root.join("daemon.version")
    }

    pub fn log(&self) -> PathBuf {
        self.daemon().log()
    }

    pub fn registry(&self) -> PathBuf {
        self.root.join("registry.json")
    }

    /// The secret app-launched agents present over HTTP.
    pub fn mcp_token(&self) -> PathBuf {
        self.root.join("mcp.token")
    }

    /// A terminal's own folder: its logs, screenshots and saved snapshot.
    pub fn terminal(&self, handle: &Handle) -> PathBuf {
        self.root.join("terminals").join(handle.as_str())
    }

    /// One of a terminal's logs.
    pub fn journal(&self, handle: &Handle, kind: crate::log::LogKind) -> PathBuf {
        self.terminal(handle).join(kind.file_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_sit_under_the_root() {
        let dir = TermDir::at("/data/term");
        assert_eq!(dir.socket(), PathBuf::from("/data/term/daemon.sock"));
        assert_eq!(dir.contained(), PathBuf::from("/data/term/contained.sock"));
        assert_eq!(dir.registry(), PathBuf::from("/data/term/registry.json"));
        assert_eq!(
            dir.terminal(&Handle("term_x".into())),
            PathBuf::from("/data/term/terminals/term_x")
        );
    }
}
