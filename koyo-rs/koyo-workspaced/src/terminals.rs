//! The host's terminal daemon, as the service reaches it to say what runs in a worktree and to
//! stop that before the worktree goes (`docs/remote.md` 7.2): only connected to, at the socket its
//! command line names, and never started. With no daemon listening there, the host runs no
//! terminals, and none run in any worktree.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_term_control::{
    ClientKind, Connection, Hello, RequestBody, ResponseBody, Selector, TerminalRecord,
};
use koyo_workspace_control::{Code, Failure, Terminal};

/// The host's terminal daemon.
#[derive(Clone, Debug)]
pub struct Terminals {
    /// The socket it listens on when it runs.
    socket: PathBuf,
    /// The release this service came with, said in its hello.
    release: String,
}

impl Terminals {
    pub fn new(socket: PathBuf, release: String) -> Terminals {
        Terminals { socket, release }
    }

    /// The terminals that run in the worktree at `path`, by name.
    pub fn running_in(&self, path: &Path) -> Result<Vec<Terminal>, Failure> {
        let Some(daemon) = self.connect()? else {
            return Ok(Vec::new());
        };
        let mut terminals: Vec<Terminal> = (daemon.list(path)?.iter()).map(terminal).collect();
        terminals.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(terminals)
    }

    /// Stops every terminal that runs in the worktree at `path`, one after the other, each
    /// gone once the daemon answers, so none of their programs is left in a folder about to go.
    pub fn stop_in(&self, path: &Path) -> Result<(), Failure> {
        let Some(daemon) = self.connect()? else {
            return Ok(());
        };
        for record in daemon.list(path)? {
            let close = RequestBody::Close {
                handle: record.handle.clone(),
                force: true,
            };
            daemon.0.request(close).map_err(|error| {
                failure(format!("Couldn't stop the terminal {}: {error}", record.name))
            })?;
        }
        Ok(())
    }

    /// A connection to the daemon, or none when no daemon listens on its socket.
    fn connect(&self) -> Result<Option<Daemon>, Failure> {
        let stream = match koyo_daemon::connect(&self.socket) {
            Ok(stream) => stream,
            Err(error) if koyo_daemon::not_running(&error) => return Ok(None),
            Err(error) => {
                return Err(failure(format!(
                    "Couldn't reach the terminals at {}: {error}",
                    self.socket.display()
                )));
            }
        };
        let hello = Hello::new(ClientKind::App, "koyo-workspaced", self.release.clone());
        let (inbox, _) = koyo_term_control::client::inbox();
        let (connection, _) = Connection::over(stream, &hello, inbox)
            .map_err(|error| failure(format!("Couldn't reach the terminals: {error}")))?;
        Ok(Some(Daemon(connection)))
    }
}

/// A connection to the terminal daemon, closed when dropped.
struct Daemon(Arc<Connection>);

impl Daemon {
    /// The records of the terminals that run in the worktree at `path`.
    fn list(&self, path: &Path) -> Result<Vec<TerminalRecord>, Failure> {
        let listing = RequestBody::ListTerminals {
            worktree: Some(Selector::Path(path.to_owned())),
            status: None,
        };
        match self.0.request(listing) {
            Ok(ResponseBody::Terminals { terminals }) => {
                Ok(terminals.into_iter().map(|summary| summary.record).collect())
            }
            Ok(other) => Err(failure(format!(
                "The terminals answered a list with {other:?}."
            ))),
            Err(error) => Err(failure(format!(
                "Couldn't list the terminals in {}: {error}",
                path.display()
            ))),
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// What the person is told of a terminal that runs in a worktree.
fn terminal(record: &TerminalRecord) -> Terminal {
    Terminal {
        name: record.name.clone(),
        status: record.status,
        reason: record.status_reason.clone(),
        chat: record.chat.as_ref().map(|chat| chat.provider.clone()),
    }
}

fn failure(message: String) -> Failure {
    Failure::new(Code::Internal, message)
}
