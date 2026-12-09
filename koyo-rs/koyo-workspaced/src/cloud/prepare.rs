//! The host's preparation for Cloud, from its start, each step said as it's taken: Incus read,
//! Koyo's storage pool found or made from the disk's free space, its bridge, its projects and
//! their profiles, which take the machine's cores, as Incus counts them, and the memory its
//! kernel has, as they are now, a container's network proved, and the base found or built. It
//! changes no Incus object but these, and makes each only when it's missing.

use std::io;
use std::path::Path;

use koyo_incus::{Cause, Client, IncusError, Space};
use koyo_workspace_control::{Cloud, Pool, Readiness, Step, Unready};

use super::{base, check, objects};

/// The project Koyo's worktrees' containers are in (`docs/cloud.md` C11).
pub const WORKTREES: &str = "koyo";
/// The project the base, and each environment's snapshot, are in.
pub const ENVIRONMENTS: &str = "koyo-environments";

/// Incus on the host, as the preparation reaches it, and the host's disk and memory, which
/// Koyo's objects are sized from.
pub struct Incus<'a> {
    /// The socket Incus listens on.
    pub socket: &'a Path,
    /// The space free on the disk Incus keeps its files on, which Koyo's storage pool is sized
    /// from.
    pub free_disk: &'a dyn Fn() -> io::Result<u64>,
    /// The memory the host's kernel has (`MemTotal`), which its containers share but for what
    /// the system keeps: less than the memory installed, which is what Incus counts.
    pub memory: &'a dyn Fn() -> io::Result<u64>,
}

/// Prepares the host for Cloud from its start, Cloud on it `before` as it was, saying each
/// change to it as it goes with `say`, and returns how it ended: ready, or why not.
pub fn prepare(incus: &Incus<'_>, before: Cloud, say: &dyn Fn(&Cloud)) -> Cloud {
    let mut preparation = Preparation {
        incus,
        say,
        now: Cloud {
            readiness: Readiness::Preparing { step: None },
            ..before
        },
    };
    preparation.tell();
    let readiness = match preparation.run() {
        Ok(()) => Readiness::Ready,
        Err(reason) => Readiness::NotReady { reason },
    };
    Cloud {
        readiness,
        ..preparation.now
    }
}

struct Preparation<'a> {
    incus: &'a Incus<'a>,
    say: &'a dyn Fn(&Cloud),
    now: Cloud,
}

impl Preparation<'_> {
    fn run(&mut self) -> Result<(), Unready> {
        let server = self.client("default");
        self.now.incus = server.server().map_err(|error| unready(&error))?.version;
        self.tell();
        let resources = server.resources().map_err(|error| unready(&error))?;
        let memory = (self.incus.memory)().map_err(|error| Unready::Failed {
            detail: error.to_string(),
        })?;
        let profile = objects::profile(resources.cores, memory)?;
        self.pool(&server)?;
        objects::bridge(&server).map_err(|error| unready(&error))?;
        for project in [WORKTREES, ENVIRONMENTS] {
            objects::project(&self.client(project), &profile).map_err(|error| unready(&error))?;
        }
        let environments = self.client(ENVIRONMENTS);
        self.step(Step::Network);
        check::network(&environments)?;
        if !base::exists(&environments).map_err(|error| unready(&error))? {
            self.step(Step::Base);
            base::build(&environments)?;
        }
        let space = server.pool_space(objects::POOL).map_err(|error| unready(&error))?;
        self.now.pool = Some(pool(space));
        Ok(())
    }

    /// Finds Koyo's storage pool, or makes it of the disk's free space less what the system
    /// keeps; then reads its space.
    fn pool(&mut self, server: &Client) -> Result<(), Unready> {
        match server.pool(objects::POOL) {
            Ok(_) => {}
            Err(error) if error.is_not_found() => {
                let free = (self.incus.free_disk)().map_err(|error| Unready::Failed {
                    detail: error.to_string(),
                })?;
                let size = objects::pool_size(free)?;
                self.step(Step::Storage {
                    size,
                    left: objects::DISK_KEPT,
                });
                objects::make_pool(server, size).map_err(|error| unready(&error))?;
            }
            Err(error) => return Err(unready(&error)),
        }
        let space = server.pool_space(objects::POOL).map_err(|error| unready(&error))?;
        self.now.pool = Some(pool(space));
        self.tell();
        Ok(())
    }

    fn client(&self, project: &str) -> Client {
        Client::new(self.incus.socket, project)
    }

    fn step(&mut self, step: Step) {
        self.now.readiness = Readiness::Preparing { step: Some(step) };
        self.tell();
    }

    fn tell(&self) {
        (self.say)(&self.now);
    }
}

/// A pool's size and free space, as the wire says them.
fn pool(space: Space) -> Pool {
    Pool {
        size: space.total,
        free: space.total.saturating_sub(space.used),
    }
}

/// Why the host isn't ready, as a request to Incus failed: nothing at its socket, or nothing
/// listening there, is Incus not there or not running; a socket that refuses the service's
/// user, a user not in `incus-admin`; anything else, in Incus's words.
pub fn unready(error: &IncusError) -> Unready {
    match &error.cause {
        Cause::Connection {
            kind: io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused,
            ..
        } => Unready::NoIncus,
        Cause::Connection {
            kind: io::ErrorKind::PermissionDenied,
            ..
        } => Unready::NotAllowed,
        Cause::Connection { .. } | Cause::Incus { .. } | Cause::Answer(_) => Unready::Failed {
            detail: error.to_string(),
        },
    }
}
