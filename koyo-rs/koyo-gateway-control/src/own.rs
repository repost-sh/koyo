//! The machine's own gateway: the one in its data folder, which its clients start when none
//! runs, as the machine's other daemons are (`koyo_daemon::connect_or_start`): through the
//! service manager while remote access keeps it as a job, which has it on the network, else with
//! the command a client starts it with, which has it on none, keeping the pool's records and what
//! a process started here is given for this machine alone. A client meets a gateway of its own
//! build's [`DAEMON_VERSION`], as the version file beside its socket says, or has it replaced,
//! read before a word is said to it, as a gateway of another build may speak another wire
//! altogether. Another host's services are reached through it (`GatewayDir::hosts`).

use std::io;
use std::process::Command;
use std::sync::Arc;

use koyo_pool_api::local::{Client, DAEMON_VERSION};

use crate::paths::GatewayDir;

type Starter = Arc<dyn Fn() -> Command + Send + Sync>;

/// The gateway in `dir`, started with `command` when none runs.
#[derive(Clone)]
pub struct OwnGateway {
    dir: GatewayDir,
    command: Starter,
}

impl OwnGateway {
    /// The gateway in `dir`, which `command` starts: the program and the words before the
    /// `--dir` starting it adds.
    pub fn new(dir: GatewayDir, command: impl Fn() -> Command + Send + Sync + 'static) -> Self {
        OwnGateway {
            dir,
            command: Arc::new(command),
        }
    }

    pub fn dir(&self) -> &GatewayDir {
        &self.dir
    }

    /// A client of it, started when none runs. One of another build is stopped ([`stop`]), and
    /// this build's started in its place.
    ///
    /// # Errors
    /// Why it couldn't be started, stopped or reached.
    pub fn connect(&self) -> io::Result<Client> {
        let daemon = self.dir.daemon();
        let pipe = koyo_daemon::connect_or_start(&daemon, || (self.command)())?;
        if koyo_daemon::other_build(&daemon, DAEMON_VERSION).is_none() {
            return Client::on(pipe);
        }
        drop(pipe);
        stop(&self.dir)?;
        Client::on(koyo_daemon::connect_or_start(&daemon, || (self.command)())?)
    }
}

/// Stops the gateway in `dir` so another build's can start in its place: one of this build's
/// asked over its socket, one of another through the pid its lock holds (`koyo_daemon::stop`),
/// as it may speak another wire altogether; through the service manager when its job is
/// registered. Returns once nothing listens in its folder.
///
/// # Errors
/// Why it couldn't be stopped.
pub fn stop(dir: &GatewayDir) -> io::Result<()> {
    let daemon = dir.daemon();
    let ours = koyo_daemon::other_build(&daemon, DAEMON_VERSION).is_none();
    koyo_daemon::stop(&daemon, |stream| {
        ours && Client::on(stream).is_ok_and(|client| client.shutdown().is_ok())
    })
}

impl std::fmt::Debug for OwnGateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnGateway")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}
