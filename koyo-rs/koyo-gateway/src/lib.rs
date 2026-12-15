//! The gateway: the machine's only face on the network (`docs/remote.md` 5). It holds the
//! device's key and this host's copy of the pool, listens on Tailscale's interface alone,
//! admits the pool's members and devices presenting a code it showed, keeps a control
//! connection to every host of the pool it can reach, and forwards service connections to the
//! daemons' sockets, knowing nothing of their protocols, but for the Mac's app, whose calls it
//! passes on one by one, each naming the device it came from (`proxy`). Its local socket is how this user's
//! processes work it, follow its state and reach other hosts' services
//! (`koyo_gateway_control::protocol`). On a Mac, asked to, it holds off idle sleep while plugged
//! in (`awake`). Asked by a member, whatever wire number either speaks, it updates this host with
//! the [`Updater`] it's given (`updating`). Beside the pool it keeps the pool's records, which
//! any device of it may write (`docs/hosts.md` 5.2), merged on every control connection as the
//! pool is, and the contents they name, fetched from a device that has them (`fetch`) and
//! served to members that lack them (`contents`); this user's processes write, read and follow
//! them on its local socket (`following`), and keeps them a file for each kind (`record_files`).
//! It keeps the harnesses' files of the user it runs as the same as the pool's, through those
//! records, records the version of each harness the user has, and installs a harness the pool
//! has a newer version of (`harnesses`); decides what a Claude Code or a terminal started on
//! this machine is given of the pool's account in use (`accounts`); and records the usage of the
//! pool's accounts this machine's chats hear (`readings`).
//!
//! It runs whether remote access is on or off. Off, its clients start it on no network
//! (`--network none`): it keeps the records and decides what a process started here is given
//! all the same, and listens nowhere, calls no one and keeps nothing awake. On, the service
//! manager keeps it on Tailscale.
//!
//! Run as `koyo-gateway [--dir <folder>] ...` (`config::USAGE`). The folder defaults to the
//! app's data folder (`KOYO_DATA_DIR`) plus `gateway`; the port it listens on is a setting in
//! it (`settings`); `--foreground` logs to stderr, not the file. Threads and blocking sockets throughout, as the terminal daemon.

mod accounts;
mod awake;
mod codes;
mod config;
mod contents;
mod dialer;
mod feed;
mod fetch;
mod following;
mod follows;
mod forward;
mod gateway;
mod harnesses;
mod inbound;
mod key;
mod links;
mod local;
mod net;
mod outbound;
mod proxy;
mod readings;
mod record_files;
mod run;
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
/// and says how it ended. `release` is the Koyo release it came with, which it says in every
/// hello on the wire, and `commit` the commit it was built from, which with the release is the
/// build this device says in its entry of the pool; `updater` what updates this host when a member asks
/// (`docs/remote.md` 7.6), as the program that runs the gateway does for the install it is, or
/// `None` where it doesn't update itself. Call it before anything else in the process sets a
/// logger or starts a thread.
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
