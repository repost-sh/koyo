//! The daemon's second socket, `contained.sock`, which a worktree's container reaches through the
//! agent host's pipe: the agent host writes one line on it before any byte of the container's,
//! `{"worktree":"<work>/<name>"}`, naming the container's worktree, and the connection is then
//! served as the door of that container (`Origin::Door`): its sessions are held to that
//! worktree's terminals as agents, whatever they say of themselves. Their reach is the
//! listener's and the line's, never the client's: nothing the client sends sets or widens it.

use std::fs;
use std::io::{self, Read as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use koyo_place::{Place, Places};
use koyo_rpc::{Accepted, Origin};
use koyo_term_control::{Actor, ActorKind, ErrorCode, ProtocolError, TermDir, WorktreeRef};
use serde::Deserialize;

use crate::server::Daemon;

/// The longest line the agent host may write: a path and its JSON, with room to spare.
const LINE_LIMIT: usize = 16 << 10;
/// How long the agent host may take to write it.
const LINE_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);

/// What a client reaches, which the listener that accepted it decides before anything the
/// client writes is read.
#[derive(Clone, Debug)]
pub enum TermReach {
    /// A client of the daemon's own socket: every terminal and the daemon itself.
    Daemon,
    /// A client of `contained.sock`: the terminals of one container's worktree, as an agent.
    Worktree(Held),
}

/// The worktree a client of `contained.sock` is held to: a container's worktree folder,
/// `<work>/<name>`, as the agent host's line named it.
#[derive(Clone, Debug)]
pub struct Held {
    folder: PathBuf,
    container: String,
}

impl Held {
    /// The worktree's folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The worktree of the container `name` of `places`.
    pub fn named(places: &Places, name: &str) -> Held {
        let container = places.container(name);
        Held {
            folder: container.worktree(),
            container: name.to_owned(),
        }
    }

    /// Who the client is: an agent, named by the container and its session, labelled with
    /// the name its hello gives, whatever kind its hello says.
    pub fn actor(&self, name: &str, id: u32) -> Actor {
        Actor {
            kind: ActorKind::Agent,
            id: format!("held:{}:{id:x}", self.container),
            label: name.to_owned(),
        }
    }

    /// Whether a terminal of `worktree` is in this one.
    pub fn has(&self, worktree: Option<&WorktreeRef>) -> bool {
        worktree.is_some_and(|worktree| worktree.path == self.folder)
    }
}

/// The agent host's line.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    worktree: PathBuf,
}

/// Listens on `contained.sock` in the daemon's folder, which its claim made the user's alone: a
/// socket left there by a daemon gone is replaced, the claim's lock being this daemon's, and the
/// socket is made the user's alone (0600), as the daemon's own is.
pub fn listen(dir: &TermDir) -> io::Result<UnixListener> {
    let path = dir.contained();
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = koyo_daemon::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Takes a connection to `contained.sock`, on its own thread: the agent host's line names the
/// worktree its client is held to, and the connection is handed to the server as the door of
/// that worktree's container. A line that names no container's worktree ends the connection.
pub fn accept(daemon: &Arc<Daemon>, accepted: &Accepted<Origin>, mut stream: UnixStream) {
    let line = match read_line(&mut stream) {
        Ok(line) => line,
        Err(error) => {
            log::info!("a connection to contained.sock ended before its line: {error}");
            return;
        }
    };
    match held(&daemon.host.places, &line) {
        Ok(held) => {
            log::info!("a connection is held to {}", held.folder.display());
            if let Err(error) = accepted.hand(stream, Origin::Door(held.container)) {
                log::warn!("couldn't serve a connection to contained.sock: {error}");
            }
        }
        Err(error) => log::warn!("a connection to contained.sock was refused: {error}"),
    }
}

/// The line, read a byte at a time so nothing of what follows it is taken, all of it within
/// [`LINE_WITHIN`].
fn read_line(stream: &mut UnixStream) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + LINE_WITHIN;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "no line in time"));
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut byte) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "closed before its line",
                ));
            }
            Ok(_) if byte[0] == b'\n' => return Ok(line),
            Ok(_) if line.len() == LINE_LIMIT => {
                return Err(io::Error::other(format!(
                    "a line longer than {LINE_LIMIT} bytes"
                )));
            }
            Ok(_) => line.push(byte[0]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

/// The worktree `line` names, when it is a container's worktree folder, absolute and plain:
/// `<work>/<name>`, as the agent host names the container of the socket it came on.
fn held(places: &Places, line: &[u8]) -> Result<Held, ProtocolError> {
    let line: Line = serde_json::from_slice(line).map_err(|error| {
        invalid(format!(
            "the first line must be {{\"worktree\":\"<folder>\"}}: {error}"
        ))
    })?;
    let folder = line.worktree;
    let plain = folder.is_absolute()
        && (folder.components()).all(|part| matches!(part, Component::RootDir | Component::Normal(_)));
    match places.of(&folder) {
        Place::Container(container) if plain && container.worktree() == folder => Ok(Held {
            container: container.name().to_owned(),
            folder,
        }),
        Place::Container(_) | Place::Here => Err(invalid(format!(
            "{} isn't a container's worktree",
            folder.display()
        ))),
    }
}

fn invalid(message: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::InvalidArgument, message)
}

#[cfg(test)]
mod tests;
