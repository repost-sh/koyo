//! The host's terminal daemon, as the service reaches it to say what runs in a worktree, to stop
//! that before the worktree goes, and to run a Cloud worktree's processes
//! as its container starts, and followed, to hear it go and come back, as it does when it
//! restarts: only connected to, at the socket its command line names, and never started, as
//! Koyo's own service (`ClientKind::Koyo`), so what it opens is Koyo's. Each session lasts as
//! long as the connection it was opened on. With no daemon listening there, the host runs no
//! terminals, and none run in any worktree.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::Receiver;
use koyo_term_control::{
    ClientKind, Connection, Event, Hello, Naming, OpenRequest, Place, Program, Selector,
    TerminalRecord,
};
use koyo_workspace_control::{Code, Failure, Terminal};

/// What a start that has processes to run says when no terminal daemon listens.
const NOT_RUNNING: &str = "the terminals aren't running";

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
        let Some((daemon, _)) = self.connect()? else {
            return Ok(Vec::new());
        };
        let mut terminals: Vec<Terminal> = (daemon.list(path)?.iter()).map(terminal).collect();
        terminals.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(terminals)
    }

    /// Stops every terminal that runs in the worktree at `path`, one after the other, each
    /// gone once the daemon answers, so none of their programs is left in a folder about to go.
    pub fn stop_in(&self, path: &Path) -> Result<(), Failure> {
        let Some((daemon, _)) = self.connect()? else {
            return Ok(());
        };
        for record in daemon.list(path)? {
            daemon.0.close_terminal(&record.handle).map_err(|error| {
                failure(format!("Couldn't stop the terminal {}: {error}", record.name))
            })?;
        }
        Ok(())
    }

    /// Runs each of `processes`, by its name, in the worktree at `path`, in a terminal of its own
    /// called by that name: its command, a line run there by the login shell. A terminal whose
    /// process runs is left as it is, and one whose process ended runs again, its command as
    /// asked now. That the terminals aren't running, when no daemon listens and there's a
    /// process.
    pub fn run_processes(&self, path: &Path, processes: &[(&str, &str)]) -> Result<(), Failure> {
        if processes.is_empty() {
            return Ok(());
        }
        let (daemon, _) = (self.connect()?).ok_or_else(|| failure(NOT_RUNNING.to_owned()))?;
        for (name, command) in processes {
            let open = OpenRequest {
                respawn: true,
                ..OpenRequest::new(
                    Place::worktree(Selector::Path(path.to_owned())),
                    Naming::Exactly((*name).to_owned()),
                    Program::Line((*command).to_owned()),
                )
            };
            (daemon.0.open(&open))
                .map_err(|error| failure(format!("Couldn't run {name}: {error}")))?;
        }
        Ok(())
    }

    /// The daemon followed: a session with it, which ends as it goes; none when no daemon
    /// listens on its socket.
    pub fn follow(&self) -> Result<Option<Followed>, Failure> {
        let followed = self.connect()?;
        Ok(followed.map(|(daemon, heard)| Followed {
            _daemon: daemon,
            heard,
        }))
    }

    /// A session with the daemon, and what it says unasked in it, which ends with it; or none
    /// when no daemon listens on its socket.
    fn connect(&self) -> Result<Option<(Daemon, Receiver<Event>)>, Failure> {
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
        let hello = Hello::new(ClientKind::Koyo, "koyo-workspaced", self.release.clone());
        let (connection, heard) = Connection::on(stream, &hello)
            .map_err(|error| failure(format!("Couldn't reach the terminals: {error}")))?;
        Ok(Some((Daemon(connection), heard)))
    }
}

/// The daemon followed: its session, held open, and what it says in it unasked, which ends as
/// the daemon goes.
pub struct Followed {
    _daemon: Daemon,
    heard: Receiver<Event>,
}

impl Followed {
    /// What the daemon says unasked, which ends once it's gone.
    pub fn heard(&self) -> &Receiver<Event> {
        &self.heard
    }
}

/// A session with the terminal daemon, which ends as it's dropped.
struct Daemon(Arc<Connection>);

impl Daemon {
    /// The records of the terminals that run in the worktree at `path`.
    fn list(&self, path: &Path) -> Result<Vec<TerminalRecord>, Failure> {
        let worktree = Selector::Path(path.to_owned());
        match self.0.list_terminals(Some(&worktree), &[]) {
            Ok(terminals) => Ok(terminals.into_iter().map(|summary| summary.record).collect()),
            Err(error) => Err(failure(format!(
                "Couldn't list the terminals in {}: {error}",
                path.display()
            ))),
        }
    }
}

/// What the person is told of a terminal that runs in a worktree: one that runs a chat of a
/// harness this build doesn't run is told as the terminal it is.
fn terminal(record: &TerminalRecord) -> Terminal {
    Terminal {
        name: record.name.clone(),
        status: record.status,
        reason: record.status_reason.clone(),
        chat: record.chat.as_ref().and_then(|chat| chat.provider.parse().ok()),
    }
}

fn failure(message: String) -> Failure {
    Failure::new(Code::Internal, message)
}
