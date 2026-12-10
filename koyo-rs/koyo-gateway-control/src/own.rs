//! The machine's own gateway: the one in its data folder, which its clients start when none
//! runs, as the machine's other daemons are (`koyo_daemon::connect_or_start`): through the
//! service manager while remote access keeps it as a job, which has it on the network, else with
//! the command a client starts it with, which has it on none, keeping the pool's records and what
//! a process started here is given for this machine alone. A client meets a gateway of its own
//! build's [`DAEMON_VERSION`] or has it replaced. Another host's services are reached through it.

use std::process::Command;
use std::sync::Arc;

use crate::client::{Client, ClientError};
use crate::paths::GatewayDir;
use crate::protocol::DAEMON_VERSION;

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

    /// A client of it, started when none runs. One of another build is stopped, through the
    /// service manager when its job is registered (`koyo_daemon::stop`), and this build's started
    /// in its place.
    ///
    /// # Errors
    /// Why it couldn't be started, stopped or reached.
    pub fn connect(&self) -> Result<Client, ClientError> {
        let client = self.reach()?;
        if client.welcome().version == DAEMON_VERSION {
            return Ok(client);
        }
        drop(client);
        koyo_daemon::stop(&self.dir.daemon(), |stream| {
            Client::over(stream).and_then(Client::stop).is_ok()
        })?;
        self.reach()
    }

    fn reach(&self) -> Result<Client, ClientError> {
        Client::over(koyo_daemon::connect_or_start(&self.dir.daemon(), || {
            (self.command)()
        })?)
    }
}

impl std::fmt::Debug for OwnGateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnGateway")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}
