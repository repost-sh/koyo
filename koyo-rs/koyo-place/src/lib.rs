//! Where a checkout is, and Koyo's one way to run a process and read or write a file there
//! (`docs/cloud.md` 3.3): this machine, or a worktree's container on a server, reached through
//! Incus's API (C9).
//!
//! A folder in the work folder, `/var/lib/koyo/work/<name>/…`, is the container `<name>`'s
//! (C11); any other is this machine's, whose processes and files the caller runs and reads as it
//! always has. In a container:
//!
//! - every process runs as its user `koyo`, uid and gid 1000, in the folder it is given;
//! - its environment is the one Koyo gives it, the container's `HOME`, `USER` and `LOGNAME` set
//!   over it, never the server's own; it reaches the process through a file of `koyo`'s alone,
//!   in a folder of `koyo`'s alone in its home ([`Layout::records`]), that the process's first
//!   step reads and removes, never through Incus's request, which Incus would put on a command
//!   line, so none of it is ever on one (`given`);
//! - Koyo's own work (git, a folder made, a file's size), which Koyo waits on and never signals,
//!   runs its argv as it is ([`Container::run`]);
//! - the person's programs (a terminal, a harness) run in a login shell, which loads the
//!   project's environment, or plain ([`Shell`]), and record their process id in the container
//!   as they start, so a later signal, by name, a second exec of `/bin/sh`'s builtins, reaches
//!   the foreground job of their terminal, or their own process group, which ends with a piped
//!   one ([`Container::start`], [`Running::signal`]);
//! - the person's scripts (a project's `install` and `start`) run in a login shell, waited on,
//!   and what they leave running runs on ([`Container::run_script`]);
//! - files are read, written as `koyo`, and removed through Incus, never on the server's disk
//!   (C8);
//! - a process here runs a program there, with a terminal of its own, through `koyo container
//!   exec`, whose words and command are [`container_exec`]'s.
//!
//! Where a container keeps these, its [`Layout`], is a value, a server's or a test's, and so is
//! where a machine's containers are, its Incus and their layout ([`Site`]).
//!
//! Requests block the calling thread, as koyo-incus's do.

pub mod container_exec;
mod exec;
mod files;
mod given;
mod recorded;
mod script;
mod signal;
mod site;
#[cfg(feature = "testing")]
pub mod testing;

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher as _, Hasher as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub use exec::{Exec, Process, Run};
pub use koyo_incus::{Client, Config, IncusError, Input, Output, Size, Window};
pub use recorded::{Piped, Running, Shell, Terminal};
pub use script::login_here;
pub use signal::SignalError;
pub use site::{DOORS, HOME, INCUS, Site, WORK};

/// The Incus project that holds a server's worktrees' containers, and nothing else (3.2).
pub const PROJECT: &str = "koyo";

/// The user every process in a container runs as, `koyo`: its uid and gid.
pub const UID: u32 = 1000;
pub const GID: u32 = 1000;

/// `koyo`'s name in a container, which its processes' `USER` and `LOGNAME` say.
const USER: &str = "koyo";

/// The folders a container's processes are given, as paths in the container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Where the worktrees are, each the folder `<work>/<name>` in its container `<name>`
    /// (C11).
    pub work: String,
    /// `koyo`'s home, its processes' `HOME`, on the container's disk.
    pub home: String,
    /// The folder of the containers' doors, each `<doors>/<name>.sock` in its container, where
    /// the containers' paths are this machine's, as a stand-in's are: apart from the agent host's
    /// own socket. `None` on a server, where each container's door is at the agent host's own
    /// socket's path in it ([`Layout::door`]).
    pub doors: Option<String>,
}

/// The places of one machine's checkouts: this machine's own, and its worktrees' containers.
#[derive(Clone, Debug)]
pub struct Places {
    incus: Client,
    layout: Layout,
}

/// Where a checkout is.
#[derive(Clone, Debug)]
pub enum Place {
    /// This machine.
    Here,
    /// A worktree's container.
    Container(Container),
}

/// A worktree's container, through Incus.
#[derive(Clone, Debug)]
pub struct Container {
    incus: Client,
    name: String,
    layout: Layout,
}

impl Layout {
    /// A server's containers': `/var/lib/koyo/work` and `/home/koyo`.
    pub fn server() -> Layout {
        Layout {
            work: "/var/lib/koyo/work".to_owned(),
            home: "/home/koyo".to_owned(),
            doors: None,
        }
    }

    /// The door of container `name`, in it: where the agent host's socket for that container is
    /// put there, of a machine whose Koyo keeps its data in `data`. On a server the agent host's
    /// own socket's path, `<data>/agents/host.sock`, which a CLI chat's reporter of the server's
    /// `koyo` dials there as it would on the server; with [`Layout::doors`],
    /// `<doors>/<name>.sock`.
    pub fn door(&self, name: &str, data: &Path) -> PathBuf {
        match &self.doors {
            None => koyo_daemon::agent_host::dir(data).socket(),
            Some(doors) => Path::new(doors).join(format!("{name}.sock")),
        }
    }

    /// Koyo's own folder in the home, `<home>/.koyo`.
    pub(crate) fn koyo(&self) -> String {
        format!("{}/.koyo", self.home)
    }

    /// Where an exec's files are, the file of its environment and its pid record:
    /// `<home>/.koyo/exec`, a folder of `koyo`'s alone on the container's disk, which the place
    /// makes before it writes there. Never `/tmp`, over which a container that has just started
    /// mounts a new, empty one as it boots, hiding what was written there before (3.3).
    pub fn records(&self) -> String {
        format!("{}/exec", self.koyo())
    }

    /// The container's own repository, of which each checkout in the work folder is a worktree:
    /// `repository.git` beside the work folder, `/var/lib/koyo/repository.git` in a server's
    /// (3.2).
    pub fn repository(&self) -> String {
        let repository = Path::new(&self.work).with_file_name("repository.git");
        repository.to_string_lossy().into_owned()
    }
}

impl Places {
    /// `incus`'s containers, laid out as `layout` says.
    pub fn new(incus: Client, layout: Layout) -> Places {
        Places { incus, layout }
    }

    /// Where its containers are, which a program it starts that reaches them is told.
    pub fn site(&self) -> Site {
        Site {
            incus: self.incus.socket().to_owned(),
            layout: self.layout.clone(),
        }
    }

    /// The place of `folder`: the container `<name>` for a folder in the work folder's
    /// `<name>`, this machine for any other.
    pub fn of(&self, folder: &Path) -> Place {
        let inside = folder.strip_prefix(&self.layout.work).ok();
        match inside.and_then(|inside| inside.components().next()) {
            Some(Component::Normal(name)) => Place::Container(Container {
                incus: self.incus.clone(),
                name: name.to_string_lossy().into_owned(),
                layout: self.layout.clone(),
            }),
            _ => Place::Here,
        }
    }
}

impl Container {
    /// Its name in Incus, which is its worktree's folder's in the work folder.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its worktree's folder, `<work>/<name>` (C11).
    pub fn worktree(&self) -> PathBuf {
        Path::new(&self.layout.work).join(&self.name)
    }

    /// `koyo`'s home in it, which its processes' `HOME` says (its [`Layout`]'s).
    pub fn home(&self) -> &str {
        &self.layout.home
    }
}

/// A name for a new file of Koyo's, `prefix` and digits no other file of this process's has,
/// which say nothing of what it holds: an exec's in a container, or a program's environment
/// here.
pub(crate) fn fresh(prefix: &str) -> String {
    static MADE: AtomicU64 = AtomicU64::new(0);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(MADE.fetch_add(1, Ordering::Relaxed));
    format!("{prefix}-{:016x}", hasher.finish())
}
