//! What a client reaches, which the listener that took its connection and the caller the gateway
//! named decide before anything the client writes is read: a client of the daemon's own socket,
//! or a device of the pool, every terminal and the daemon itself; a container, through the door
//! the gateway keeps for it (`koyo-caller: container <name>` on the forwarded socket), the
//! terminals of that container's worktree alone, as an agent, whatever it says of itself. Its
//! reach is never the client's: nothing the client sends sets or widens it.

use std::path::{Path, PathBuf};

use koyo_place::Places;
use koyo_term_control::{Actor, ActorKind, WorktreeRef};

/// What a client reaches, which its caller decides before anything the client writes is read.
#[derive(Clone, Debug)]
pub enum TermReach {
    /// A client of the daemon's own socket, or a device of the pool: every terminal and the
    /// daemon itself.
    Daemon,
    /// A container's, through its door: the terminals of its worktree, as an agent.
    Worktree(Held),
}

/// The worktree a container's client is held to: the container's worktree folder,
/// `<work>/<name>`.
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

#[cfg(test)]
mod tests;
