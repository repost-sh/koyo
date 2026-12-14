//! The app's own workspace service: the one in its data folder, which the app starts when none
//! runs and stops for its own build's to start in its place, the build its version file says
//! (`OwnWorkspace::make_current`). Only this type starts or stops it; a host's is reached over a
//! connection alone (`Client::on`).

use std::io;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::Arc;

use koyo_workspace_api::{Client, ClientError, DAEMON_VERSION};

use crate::paths::WorkspaceDir;

type Starter = Arc<dyn Fn() -> Command + Send + Sync>;

/// The service in `dir`, started with `command` when none runs.
#[derive(Clone)]
pub struct OwnWorkspace {
    dir: WorkspaceDir,
    command: Starter,
}

impl OwnWorkspace {
    /// The service in `dir`, which `command` starts: the program and the words before the
    /// `--dir` starting it adds. The app runs itself as `koyo workspace`; the tests run
    /// `koyo-workspaced`.
    pub fn new(dir: WorkspaceDir, command: impl Fn() -> Command + Send + Sync + 'static) -> Self {
        OwnWorkspace {
            dir,
            command: Arc::new(command),
        }
    }

    pub fn dir(&self) -> &WorkspaceDir {
        &self.dir
    }

    /// Connects to it, starting it when none listens.
    pub fn connect(&self) -> io::Result<UnixStream> {
        koyo_daemon::connect_or_start(&self.dir.daemon(), || (self.command)())
    }

    /// A client of it, started if need be, as Koyo's `release`, of this build's service only:
    /// one running whose version file names another build is [`ClientError::OtherBuild`], which
    /// [`OwnWorkspace::make_current`] makes way for. Nothing connected is
    /// [`ClientError::Offline`].
    pub fn client(&self, release: impl Into<String>) -> Result<Client, ClientError> {
        let pipe = self.connect().map_err(ClientError::Offline)?;
        if let Some(other) = koyo_daemon::other_build(&self.dir.daemon(), DAEMON_VERSION) {
            return Err(ClientError::OtherBuild(format!(
                "the workspace is served by another build, {other}"
            )));
        }
        Client::on(pipe, release)
    }

    /// Has it run as this build's: met running as another build's, as its version file says, it's
    /// stopped, and the next client starts this one's. A service of another build may speak
    /// another wire altogether, so it's read before a word is said to it.
    pub fn make_current(&self) -> io::Result<()> {
        let daemon = self.dir.daemon();
        let Some(other) = koyo_daemon::other_build(&daemon, DAEMON_VERSION) else {
            return Ok(());
        };
        if !koyo_daemon::listening(&daemon) {
            return Ok(());
        }
        log::info!(
            "the workspace service runs as {other}, this Koyo's is daemon {DAEMON_VERSION}: \
             restarting it"
        );
        self.stop()
    }

    /// Stops it so another build's can start in its place, through the pid its lock holds: its
    /// service has no call that stops it, so no connection, a host's through the gateway
    /// included, can stop it (`koyo_daemon::stop`). Returns once nothing listens in its folder.
    pub fn stop(&self) -> io::Result<()> {
        koyo_daemon::stop(&self.dir.daemon(), |_| false)
    }
}

impl std::fmt::Debug for OwnWorkspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnWorkspace")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}
