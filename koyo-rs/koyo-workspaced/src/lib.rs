//! The workspace service (`docs/remote.md` 7.2): the host's projects and their worktrees,
//! offered over a socket to the app on the host and, through the gateway, to every other
//! device. It keeps the host's list of projects, sent to each client that follows it as it
//! changes, each with the key it's known by (`docs/hosts.md` 3.1), and the folder new worktrees
//! go in, keeps each checkout's id with the checkout (3.2), lists and follows each project's
//! worktrees, lists what a new one starts from and makes it, says what removing one would lose
//! and what runs in it, removes it with what runs in it, and says the host's facts. Its protocol
//! is `koyo_workspace_control`'s; git is `koyo_git`'s; what runs in a worktree is the host's
//! terminal daemon's, which it only connects to.
//!
//! Run as `koyo-workspaced --terminals <socket> [--dir <folder>] [--foreground]`. The socket is
//! where the host's terminal daemon listens when it runs; the folder defaults to the app's data
//! folder (`KOYO_DATA_DIR`) plus `workspace`; `--foreground` logs to stderr, not the file.
//! Threads and blocking sockets throughout, as the other daemons.

mod config;
mod connection;
mod follow;
mod host;
mod record;
mod run;
mod service;
mod store;
mod terminals;
#[cfg(feature = "testing")]
mod testing;
mod wire;

use std::io::{self, Write as _};
use std::process::ExitCode;

pub use crate::store::carry_in;
#[cfg(feature = "testing")]
pub use crate::testing::in_process;

use crate::config::{Config, USAGE};

/// Runs the service with `args` (what follows the program or subcommand name) until it stops.
/// `release` is the Koyo release it came with, which it says in every welcome. Call it before
/// anything else in the process sets a logger or starts a thread.
pub fn main(release: &str, args: impl IntoIterator<Item = String>) -> ExitCode {
    let config = match Config::from_args(release, args) {
        Ok(config) => config,
        Err(error) => return fail(&format!("{error}; {USAGE}")),
    };
    match run::run(config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("{error}");
            fail(&error.to_string())
        }
    }
}

fn fail(message: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "koyo-workspaced: {message}");
    ExitCode::FAILURE
}
