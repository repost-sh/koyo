//! The gateway: the machine's only face on the network (DESIGN 1). It holds the device's key and
//! this host's copy of the pool, listens on Tailscale's interface alone, and is the TLS front
//! door every other device of the pool reaches this host through: each end proves its key in the
//! handshake, a member's calls of `koyo.pool.v1` are served here and every other package's passed
//! on to the daemon that serves it, each naming the device it came from, and a stranger may only
//! join, with the code this gateway shows (`front`, `served`). It keeps a connection to every
//! host of the pool it can reach, on which the pool and its records go both ways, and which
//! carries every call this machine's processes make of that host through its hosts socket
//! (`front::out`, `front::hosts`). Its local socket is how this user's processes work it, follow
//! its state, join another's pool and write, read and follow the pool's records
//! (`koyo.gateway.v1`, `served::local`). It keeps the door of each of this machine's Cloud
//! worktrees' containers, which passes a container's calls on as the container's, and a Cloud
//! chat's calls of Koyo's app to the Mac whose window acts for the chat (`doors`). On a Mac,
//! asked to, it holds off idle sleep while plugged in (`awake`). Asked by a member, it updates this host with the [`Updater`] it's given
//! (`updating`). Beside the pool it keeps the pool's records, which any device of it may write
//! (`docs/hosts.md` 5.2), merged on every exchange as the pool is, and the contents they name,
//! fetched from a device that has them (`fetch`) and served to members that lack them
//! (`contents`); it keeps them a file for each kind (`record_files`). It keeps the harnesses'
//! files of the user it runs as the same as the pool's, through those records, records the
//! version of each harness the user has, and installs a harness the pool has a newer version of
//! (`harnesses`); decides what a Claude Code or a terminal started on this machine is given of
//! the pool's account in use (`accounts`); and records the usage of the pool's accounts this
//! machine's chats hear (`readings`).
//!
//! It runs whether remote access is on or off. Off, its clients start it on no network
//! (`--network none`): it keeps the records and decides what a process started here is given
//! all the same, and listens nowhere, calls no one and keeps nothing awake. On, the service
//! manager keeps it on Tailscale.
//!
//! Run as `koyo-gateway [--dir <folder>] ...` (`config::USAGE`). The folder defaults to the
//! app's data folder (`KOYO_DATA_DIR`) plus `gateway`; the port it listens on is a setting in
//! it (`settings`); `--foreground` logs to stderr, not the file. Threads and blocking files for
//! what it keeps, and the gRPC runtime (`koyo_rpc::runtime`) for what it serves and calls.

mod accounts;
mod app_starts;
mod awake;
mod codes;
mod config;
mod contents;
mod doors;
mod feed;
mod fetch;
mod following;
mod follows;
mod front;
mod gateway;
mod harnesses;
mod key;
mod net;
mod readings;
mod record_files;
mod run;
mod served;
mod settings;
mod updating;
mod watch;

use std::io::Write as _;
use std::process::ExitCode;

use koyo_gateway_control::GatewayDir;

use crate::config::{Config, USAGE};

pub use crate::harnesses::copy;
pub use crate::updating::{Report, Updater};

/// How the daemon ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// Asked to stop, or told by a signal.
    Stopped,
    /// Removed from the pool (`docs/remote.md` 4): the gateway in this folder forgot its key and
    /// its pool, and is to listen no more, which whatever keeps it running is to know.
    Removed(GatewayDir),
    /// It couldn't run, and said why on its standard error.
    Failed,
}

impl Ended {
    /// The process's exit code for it: a failure alone fails.
    pub fn code(&self) -> ExitCode {
        match self {
            Ended::Stopped | Ended::Removed(_) => ExitCode::SUCCESS,
            Ended::Failed => ExitCode::FAILURE,
        }
    }
}

/// Runs the daemon with `args` (what follows the program or subcommand name) until it stops,
/// and says how it ended. `release` is the Koyo release it came with and `commit` the commit it
/// was built from, which together are the build this device says in its entry of the pool;
/// `updater` what updates this host when a member asks, as the program that runs the gateway
/// does for the install it is, or `None` where it doesn't update itself. Call it before anything
/// else in the process sets a logger or starts a thread.
pub fn main(
    release: &str,
    commit: &str,
    updater: Option<Box<dyn Updater>>,
    args: impl IntoIterator<Item = String>,
) -> Ended {
    let config = match Config::from_args(release, commit, args) {
        Ok(config) => config,
        Err(error) => return fail(&format!("{error}; {USAGE}")),
    };
    match run::run(config, updater) {
        Ok(ended) => ended,
        Err(error) => {
            log::error!("{error}");
            fail(&error.to_string())
        }
    }
}

fn fail(message: &str) -> Ended {
    let _ = writeln!(std::io::stderr(), "koyo-gateway: {message}");
    Ended::Failed
}
