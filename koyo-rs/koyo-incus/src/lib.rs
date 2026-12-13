//! Koyo's one client of Incus, through its REST API on its unix socket, never its command line
//! (`docs/cloud.md` C9): what a process is given, the account's token among it, goes in a
//! request, where the command line would put it in arguments every user of the server can read.
//!
//! A [`Client`] speaks for one Incus project: every instance, profile and network request
//! names it. The server ([`Client::server`]), the project itself, and storage pools are the
//! server's own. A request that starts an operation returns once the operation has ended, and
//! fails with Incus's message when it failed; an exec returns at once, its process running
//! ([`Client::exec`]). A project's lifecycle events are followed on a websocket of their own
//! ([`Client::lifecycle_events`]), which a thread of its own reads.
//!
//! Requests block the calling thread, each on a connection of its own.

mod error;
mod events;
mod exec;
mod file;
mod http;
mod instance;
mod network;
mod profile;
mod project;
mod rest;
mod server;
mod snapshot;
mod storage;
#[cfg(feature = "testing")]
pub mod testing;
mod websocket;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use error::{Cause, IncusError};
pub use events::{Events, Lifecycle};
pub use exec::{Command, Input, Output, Piped, Process, Size, Terminal, Window};
pub use file::{Contents, Folder, Push};
pub use instance::{Address, Instance, Interface, NewInstance, Source, State, StateChange};
pub use network::Network;
pub use rest::Etag;
pub use server::{Auth, Resources, Server};
pub use snapshot::Snapshot;
pub use storage::{Space, StoragePool};

/// Where Incus listens for its administrators: those in the group `incus-admin`.
pub const SOCKET: &str = "/var/lib/incus/unix.socket";

/// An object's configuration, as Incus keeps it: keys and their values.
pub type Config = BTreeMap<String, String>;

/// An instance's or a profile's devices, by name, each its configuration.
pub type Devices = BTreeMap<String, Config>;

/// Incus on `socket`, for what one project holds.
#[derive(Clone, Debug)]
pub struct Client {
    socket: PathBuf,
    project: String,
}

impl Client {
    /// Incus listening on `socket` ([`SOCKET`]), for what `project` holds.
    pub fn new(socket: impl Into<PathBuf>, project: impl Into<String>) -> Client {
        Client {
            socket: socket.into(),
            project: project.into(),
        }
    }

    /// The socket it reaches Incus on.
    pub fn socket(&self) -> &Path {
        &self.socket
    }
}
