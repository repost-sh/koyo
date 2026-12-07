//! The app's own workspace service: the one in its data folder, which the app starts when none
//! runs and stops for its own build's to start in its place. Only this type starts or stops
//! it; a host's is reached over a connection alone (`Client::over`).

use std::io;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::Arc;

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

    /// What a [`crate::Client`] of it connects with: [`OwnWorkspace::connect`].
    pub fn connector(&self) -> impl Fn() -> io::Result<UnixStream> + Send + Sync + 'static {
        let own = self.clone();
        move || own.connect()
    }

    /// Stops it so another build's can start in its place, through the pid its lock holds: its
    /// protocol carries no stop, so no connection, a host's through the gateway included, can
    /// stop it (`koyo_daemon::stop`). Returns once nothing listens in its folder.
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
