//! Cloud on the host (`docs/cloud.md` 3.1): the host made ready for worktrees in containers,
//! and how far it got. On Linux the service prepares it as it starts, on a thread of its own,
//! and again when a client asks (`PrepareCloud`, **Try Again**), one preparation at a time
//! (`prepare`): Koyo's Incus objects (`objects`), a container's network proved (`check`), and
//! the base every container is made from (`base`). Each change to Cloud on the host is sent to
//! every connection that follows it under the lock it's kept with, so the changes go out in
//! order, and one that ends a preparation is sent as the next can start.
//!
//! Once it's ready, each new worktree on the host is made in a container of its own
//! (`worktrees`), copied from its project's environment (`environment`), which is pruned as
//! Cloud turns ready and after each making; and as it turns ready, each worktree's container the
//! server's boot starts is kept running (`worktrees::keeper`), until the service stops.

mod base;
mod check;
mod compose;
pub mod environment;
mod exec;
mod nix;
mod objects;
pub mod pace;
mod prepare;
mod run;
#[cfg(test)]
mod tests;
pub mod worktrees;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use koyo_incus::Client;
use koyo_place::Layout;
use koyo_workspace_control::{Code, Failure, Readiness, Unready};
use parking_lot::Mutex;

use self::environment::Environments;
use self::environment::save::Saves;
use self::prepare::ENVIRONMENTS;
use self::worktrees::Makings;
use self::worktrees::keeper::Keepers;
use crate::follow::Follower;
use crate::service::Service;

/// Where a Linux kernel accounts for the host's memory.
pub const MEMINFO: &str = "/proc/meminfo";

/// Cloud on the host, as the service keeps it.
pub struct Cloud {
    /// The socket Incus listens on.
    socket: PathBuf,
    /// The kernel's account of the host's memory ([`MEMINFO`]).
    meminfo: PathBuf,
    /// Where its containers keep their checkouts, their repository and `koyo`'s home.
    pub layout: Layout,
    state: Mutex<State>,
    /// The project's environments being made or copied from.
    pub environments: Environments,
    /// The saves of environments set up in worktrees under way, and those that failed.
    pub saves: Saves,
    /// The makings carried out now.
    pub makings: Makings,
    /// The worktrees' containers kept running.
    pub keepers: Keepers,
}

struct State {
    now: koyo_workspace_control::Cloud,
    /// Whether a preparation is under way.
    preparing: bool,
}

impl Cloud {
    /// Cloud on a host whose Incus listens on `socket` and whose kernel accounts for its memory
    /// in `meminfo`, its containers laid out as `layout` says: a Linux host's is about to be
    /// prepared; any other isn't ready, and never is.
    pub fn new(socket: PathBuf, meminfo: PathBuf, layout: Layout) -> Cloud {
        let readiness = if cfg!(target_os = "linux") {
            Readiness::Preparing {
                done: Vec::new(),
                step: None,
            }
        } else {
            Readiness::NotReady {
                reason: Unready::NotLinux,
                done: Vec::new(),
                failed: None,
            }
        };
        let now = koyo_workspace_control::Cloud {
            incus: None,
            pool: None,
            readiness,
        };
        Cloud {
            socket,
            meminfo,
            layout,
            state: Mutex::new(State {
                now,
                preparing: false,
            }),
            environments: Environments::default(),
            saves: Saves::default(),
            makings: Makings::default(),
            keepers: Keepers::default(),
        }
    }

    /// Incus, for what `project` holds.
    pub fn client(&self, project: &str) -> Client {
        Client::new(&self.socket, project)
    }
}

impl Service {
    /// Prepares a Linux host for Cloud from its start, on a thread of its own, unless it's
    /// being prepared.
    pub(crate) fn prepare_cloud(self: &Arc<Self>) -> Result<(), Failure> {
        if !cfg!(target_os = "linux") {
            return Ok(());
        }
        let mut state = self.cloud.state.lock();
        if state.preparing {
            return Ok(());
        }
        state.preparing = true;
        let service = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("workspace-cloud".into())
            .spawn(move || service.run_preparation());
        if let Err(error) = started {
            state.preparing = false;
            return Err(Failure::new(
                Code::Internal,
                format!("Couldn't prepare the host for Cloud: {error}"),
            ));
        }
        Ok(())
    }

    /// Cloud on the host now.
    pub(crate) fn cloud(&self) -> koyo_workspace_control::Cloud {
        self.cloud.state.lock().now.clone()
    }

    /// Follows Cloud on the host for `follower`, and says it as it is now.
    pub(crate) fn follow_cloud(
        &self,
        follower: Follower<koyo_workspace_control::Cloud>,
    ) -> koyo_workspace_control::Cloud {
        let state = self.cloud.state.lock();
        self.follows.follow_cloud(&state.now, follower)
    }

    /// Has every worktree's container kept running stand aside, and ends every Editor, as the
    /// service stops.
    pub fn stop(&self) {
        self.cloud.keepers.stop();
        self.end_editors();
    }

    /// Prepares the host, telling each step to Cloud's followers, then how it ended.
    fn run_preparation(self: &Arc<Self>) {
        let socket = &self.cloud.socket;
        let free_disk = || free_disk(socket);
        let memory = || memory(&self.cloud.meminfo);
        let incus = prepare::Incus {
            socket,
            free_disk: &free_disk,
            memory: &memory,
        };
        let before = self.cloud();
        let ended = prepare::prepare(&incus, before, &|now| self.say_cloud(now, true));
        log::info!("prepared for Cloud: {:?}", ended.readiness);
        if ended.readiness == Readiness::Ready {
            let client = self.cloud.client(ENVIRONMENTS);
            environment::prune::prune(&client, &self.cloud.environments, SystemTime::now());
        }
        self.say_cloud(&ended, false);
    }

    /// Keeps `now` as Cloud on the host, a preparation under way while `preparing`, and sends
    /// it to every connection that follows it. Once it turns ready, the worktrees' containers
    /// are kept running.
    fn say_cloud(self: &Arc<Self>, now: &koyo_workspace_control::Cloud, preparing: bool) {
        let mut state = self.cloud.state.lock();
        let ready = now.readiness == Readiness::Ready && state.now.readiness != Readiness::Ready;
        state.now = now.clone();
        state.preparing = preparing;
        self.follows.tell_cloud(&state.now);
        drop(state);
        if ready {
            self.keep_containers();
        }
    }
}

/// The space free on the disk Incus keeps its files on, less what the system keeps back for
/// root, as `df` says it: the disk its socket's folder is on (`/var/lib/incus`), where it makes
/// a pool's file.
fn free_disk(socket: &Path) -> io::Result<u64> {
    let folder = socket.parent().unwrap_or(socket);
    let disk = rustix::fs::statvfs(folder).map_err(|error| {
        io::Error::other(format!(
            "couldn't read the space free on {}: {error}",
            folder.display()
        ))
    })?;
    Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
}

/// The memory the host's kernel has, as `meminfo` says it: its `MemTotal`, in bytes, the memory
/// installed less what the firmware and the kernel itself keep, which is all it can give
/// processes.
fn memory(meminfo: &Path) -> io::Result<u64> {
    let unread = |why: String| {
        let from = meminfo.display();
        io::Error::other(format!("couldn't read the memory's total from {from}: {why}"))
    };
    let said = std::fs::read_to_string(meminfo).map_err(|error| unread(error.to_string()))?;
    let kib = (said.lines())
        .find_map(|line| line.strip_prefix("MemTotal:"))
        .and_then(|total| total.trim().strip_suffix("kB"))
        .and_then(|kib| kib.trim().parse::<u64>().ok())
        .ok_or_else(|| unread("it has no MemTotal in kB".to_owned()))?;
    Ok(kib.saturating_mul(1024))
}
