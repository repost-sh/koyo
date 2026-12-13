//! The daemon's second socket, `contained.sock`, which a worktree's container reaches through the
//! agent host's pipe: the agent host writes one line on it before any byte of the container's,
//! `{"worktree":"<work>/<name>"}`, naming the container's worktree, and the connection is then
//! a client like any other, held to that worktree's terminals as an agent, whatever it says of
//! itself. Its reach is the listener's and the line's, never the client's: nothing the client
//! writes sets or widens it. What a held worktree's clients keep, and what the app opens for a
//! held seat of it, is counted against `HELD_TERMINALS` until it's closed, since it lives in the
//! daemon, outside the container's limits.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use koyo_place::{Place, Places};
use koyo_term_control::{
    Actor, ActorKind, ClientInfo, ErrorCode, HANDSHAKE_LIMIT, HELD_TERMINALS, Handle,
    ProtocolError, TermDir, WorktreeRef, held_terminals_full,
};
use parking_lot::Mutex;
use serde::Deserialize;

use crate::connection::{self, Client};
use crate::server::Daemon;

/// The longest line the agent host may write: a path and its JSON, with room to spare.
const LINE_LIMIT: usize = 16 << 10;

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

    /// Who the client is: an agent, named by the container and its connection, labelled with
    /// the name its hello gives, whatever kind its hello says.
    pub fn actor(&self, info: &ClientInfo, id: u32) -> Actor {
        Actor {
            kind: ActorKind::Agent,
            id: format!("held:{}:{id:x}", self.container),
            label: info.name.clone(),
        }
    }

    /// Whether a terminal of `worktree` is in this one.
    pub fn has(&self, worktree: Option<&WorktreeRef>) -> bool {
        worktree.is_some_and(|worktree| worktree.path == self.folder)
    }
}

/// The terminals held clients, and the app for a held seat, opened in each worktree, which
/// count against `HELD_TERMINALS` until they're closed (`TerminalRecord::held_in`), and those
/// starting.
#[derive(Default)]
pub struct Opened {
    by_worktree: Mutex<HashMap<PathBuf, Opening>>,
}

/// A worktree's terminals that started and aren't kept in the registry yet, and how many are
/// starting.
#[derive(Default)]
struct Opening {
    started: HashSet<Handle>,
    starting: usize,
}

/// Leave to start one terminal: one not held is always given it, a held one while its worktree's
/// count is under `HELD_TERMINALS`. Given back when none started.
pub struct Leave<'a> {
    opened: &'a Opened,
    worktree: Option<PathBuf>,
}

impl Opened {
    /// Leave for `client` to start a terminal of `worktree`, `asked` held or not: a held client's
    /// is held whatever it asks, one of the daemon's socket held when it asks; a held one counts
    /// against its worktree's bound, else the refusal that says it's at its bound.
    pub fn leave(
        &self,
        daemon: &Daemon,
        client: &Client,
        (worktree, asked): (Option<&Path>, bool),
    ) -> Result<Leave<'_>, ProtocolError> {
        let held = match &client.reach {
            TermReach::Worktree(held) => Some(held.folder.as_path()),
            TermReach::Daemon if asked => Some(worktree.ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::InvalidArgument,
                    "a terminal opened for a held seat is of its worktree",
                )
            })?),
            TermReach::Daemon => None,
        };
        let Some(folder) = held else {
            return Ok(Leave {
                opened: self,
                worktree: None,
            });
        };
        let mut by_worktree = self.by_worktree.lock();
        let opening = by_worktree.entry(folder.to_path_buf()).or_default();
        let kept: HashSet<Handle> = (daemon.registry.lock().iter())
            .filter(|record| record.held_in(folder))
            .map(|record| record.handle.clone())
            .collect();
        opening
            .started
            .retain(|handle| !kept.contains(handle) && daemon.session(handle).is_some());
        if kept.len() + opening.started.len() + opening.starting >= HELD_TERMINALS {
            return Err(ProtocolError::new(ErrorCode::ScopeDenied, held_terminals_full()));
        }
        opening.starting += 1;
        Ok(Leave {
            opened: self,
            worktree: Some(folder.to_path_buf()),
        })
    }
}

impl Leave<'_> {
    /// Whether the terminal started with it is held, as its record says.
    pub fn held(&self) -> bool {
        self.worktree.is_some()
    }

    /// The terminal of `handle` started with this leave: it counts until it's closed.
    pub fn started(mut self, handle: &Handle) {
        if let Some(worktree) = self.worktree.take() {
            let mut by_worktree = self.opened.by_worktree.lock();
            let opening = by_worktree.entry(worktree).or_default();
            opening.started.insert(handle.clone());
            opening.starting -= 1;
        }
    }
}

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        if let Some(worktree) = &self.worktree
            && let Some(opening) = self.opened.by_worktree.lock().get_mut(worktree)
        {
            opening.starting -= 1;
        }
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

/// Serves a connection to `contained.sock`, on its own thread: the agent host's line names the
/// worktree its client is held to, and the client is served held to it. A line that names no
/// container's worktree is answered with why, and the connection closed.
pub fn serve(daemon: &Arc<Daemon>, mut stream: UnixStream, id: u32) {
    let line = match read_line(&mut stream) {
        Ok(line) => line,
        Err(error) => {
            log::info!("connection {id} to contained.sock ended before its line: {error}");
            return;
        }
    };
    match held(&daemon.host.places, &line) {
        Ok(held) => {
            log::info!(
                "connection {id} is held to {}",
                held.folder.display()
            );
            connection::serve(daemon, stream, id, TermReach::Worktree(held));
        }
        Err(error) => {
            log::warn!("connection {id} to contained.sock was refused: {error}");
            connection::refuse(stream, id, error);
        }
    }
}

/// The line, read a byte at a time so nothing of what follows it is taken, all of it within the
/// time a hello is waited for.
fn read_line(stream: &mut UnixStream) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + HANDSHAKE_LIMIT;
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
