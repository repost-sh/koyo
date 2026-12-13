//! The app's own daemon: the one in its data folder, which the app starts when none runs, and
//! stops for its own build's to start in its place. Only this type starts or stops a daemon; a
//! host's terminals are reached over a connection alone.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_channel::Receiver;

use crate::client::{ClientError, Connection};
use crate::event::Event;
use crate::paths::TermDir;
use crate::protocol::{DAEMON_VERSION, Hello};

/// How to start the daemon: a program and the arguments that come before `--dir`. The app
/// runs itself as `koyo termd`; the command line and the tests run `koyo-termd`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl DaemonCommand {
    /// A daemon binary of its own, taking no subcommand.
    pub fn binary(program: impl Into<PathBuf>) -> DaemonCommand {
        DaemonCommand {
            program: program.into(),
            args: Vec::new(),
        }
    }

    /// The command that runs it, to which starting it adds `--dir`.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        command
    }
}

/// The daemon in `dir`, started with `command` when none runs. Its clones share whether it
/// was stopped for good.
#[derive(Clone, Debug)]
pub struct OwnDaemon {
    dir: TermDir,
    command: DaemonCommand,
    ended: Arc<AtomicBool>,
}

impl OwnDaemon {
    pub fn new(dir: TermDir, command: DaemonCommand) -> OwnDaemon {
        OwnDaemon {
            dir,
            command,
            ended: Arc::default(),
        }
    }

    /// Its folder, where it keeps its registry and each terminal's logs.
    pub fn dir(&self) -> &TermDir {
        &self.dir
    }

    /// Connects to it, starting it when none listens; nothing once it was stopped for good,
    /// so the views that lose it stay as they are rather than start it again.
    pub fn connect(&self) -> io::Result<UnixStream> {
        if self.ended.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "the terminal daemon was stopped",
            ));
        }
        koyo_daemon::connect_or_start(&self.dir.daemon(), || self.command.command())
    }

    /// A session with it, started if need be, as `Connection::on` opens one, from this
    /// build's daemon only: one whose version file names another build, or that lacks a call of
    /// this build's, is `ClientError::OtherBuild`, which `OwnDaemon::stop` makes way for. Nothing
    /// connected is `ClientError::Offline`.
    pub fn connection(
        &self,
        hello: &Hello,
    ) -> Result<(Arc<Connection>, Receiver<Event>), ClientError> {
        if self.is_running()
            && let Some(other) = self.other_build()
        {
            return Err(other_build(&other));
        }
        let pipe = self.connect().map_err(ClientError::Offline)?;
        match Connection::on(pipe, hello) {
            Err(ClientError::Behind(_)) => Err(other_build("lacking a call of this build's")),
            connected => connected,
        }
    }

    /// What the running daemon wrote of its build before it listened, when it isn't this
    /// build's: read before a word is said to it, as a daemon of another build may speak another
    /// protocol altogether.
    fn other_build(&self) -> Option<String> {
        let written = std::fs::read_to_string(self.dir.version()).unwrap_or_default();
        let daemon = written
            .lines()
            .find_map(|line| line.strip_prefix("daemon "))
            .and_then(|number| number.trim().parse::<u32>().ok());
        (daemon != Some(DAEMON_VERSION)).then(|| match daemon {
            Some(daemon) => format!("daemon {daemon}"),
            None => "a daemon that wrote no build".to_owned(),
        })
    }

    /// Whether its registry remembers terminals, which it would list if it were started now,
    /// as after a restart; reading the file needs no daemon, which is why only the app's own
    /// daemon can be asked this.
    pub fn remembers(&self) -> bool {
        !self.remembered().is_empty()
    }

    /// The terminals its registry remembers, as written: another build may have written them,
    /// so they're read as JSON rather than as this build's records.
    pub fn remembered(&self) -> Vec<serde_json::Value> {
        let Ok(text) = std::fs::read_to_string(self.dir.registry()) else {
            return Vec::new();
        };
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(serde_json::Value::Object(mut stored)) => match stored.remove("terminals") {
                Some(serde_json::Value::Array(terminals)) => terminals,
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// Whether it listens now.
    pub fn is_running(&self) -> bool {
        koyo_daemon::connect(&self.dir.socket()).is_ok()
    }

    /// From now on it isn't started, nor connected to: it's being stopped for good.
    pub fn start_no_more(&self) {
        self.ended.store(true, Ordering::Release);
    }

    /// Stops the daemon serving `dir`, whichever build's, so another can start in its place:
    /// asked to shut down when it takes `hello`, else signalled,
    /// then killed if it doesn't stop (`koyo_daemon::stop`). Returns once nothing listens in
    /// the folder. A daemon's folder is all stopping it needs: what would start one there
    /// doesn't matter.
    pub fn stop(dir: &TermDir, hello: &Hello) -> Result<(), ClientError> {
        let ask = |stream: UnixStream| {
            Connection::on(stream, hello).is_ok_and(|(connection, _)| {
                matches!(connection.shutdown(), Ok(()) | Err(ClientError::Closed))
            })
        };
        Ok(koyo_daemon::stop(&dir.daemon(), ask)?)
    }
}

fn other_build(which: &str) -> ClientError {
    ClientError::OtherBuild(format!(
        "the terminals are served by another build, {which}"
    ))
}
