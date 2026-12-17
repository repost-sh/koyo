//! The workspace service, `koyo.workspace.v1.WorkspaceService` (`rpc`): the host's projects and
//! their worktrees, offered over a socket to the app on the host and, through the gateway, to
//! every other device. It keeps the host's list of projects, sent to each client that follows it as it
//! changes, each with the key it's known by, and the folder new worktrees
//! go in, keeps each checkout's id with the checkout (3.2), lists and follows each project's
//! worktrees, and what each one's checkout changed and how its branch stands (`checkouts`), lists
//! what a new one starts from and makes it, says what removing one would lose
//! and what runs in it, removes it with what runs in it, and says the host's facts. Its values
//! and client are `koyo_workspace_control`'s, its schema `proto/koyo/workspace/v1`'s; git is
//! `koyo_git`'s; what runs in a worktree is the host's terminal daemon's, which it only connects
//! to.
//!
//! On a Linux host it prepares the host for Cloud, worktrees each in an Incus container, as it
//! starts and when a client asks again, and says how far it got (`cloud`).
//!
//! It also moves a worktree between hosts (`moves`), with its chats, reaching
//! the other host's service and agent host through the host's gateway and its own host's agent
//! host directly (`agents`); makes a worktree whose base another host reads; and has a removed
//! worktree's parked copies on other hosts removed.
//!
//! Run as `koyo-workspaced --terminals <socket> --agents <socket> --gateway <folder>
//! [--incus <socket>] [--dir <folder>] [--foreground]`. The sockets are where the host's
//! terminal daemon listens when it runs and where its agent host listens; the gateway's folder
//! is where the host's gateway listens; Incus's socket is its own unless another is given; the
//! folder defaults to the app's data folder (`KOYO_DATA_DIR`) plus
//! `workspace`; `--foreground` logs to stderr, not the file. `koyo-workspaced pipe <socket>
//! <fetch>` is the pipe a fetch of commits from another host goes through, which the service runs
//! itself; `watch` the watcher of a worktree's git, and `splice` what splices a harness's synced
//! key in, each of which it runs in a worktree's container on a server. Threads and blocking
//! calls throughout, as the other daemons, beside the runtime gRPC runs on (`koyo_rpc`), where
//! each call is handed to a thread that may block.

mod agents;
mod checkouts;
mod cloud;
mod config;
mod editor;
mod follow;
mod host;
mod moves;
mod record;
mod rpc;
mod run;
mod service;
mod splice;
mod store;
mod terminals;
#[cfg(feature = "testing")]
mod testing;
mod watch;
mod wire;

use std::io::{self, Write as _};
use std::process::ExitCode;

pub use crate::config::Own;
pub use crate::store::carry_in;
#[cfg(feature = "testing")]
pub use crate::testing::in_process;

use crate::config::{Config, USAGE};

/// Runs the service with `args` (what follows the program or subcommand name) until it stops,
/// or, after `pipe`, the pipe a fetch of a move's commits goes through (`moves::pipe`); after
/// `watch`, the watcher of a worktree's git (`watch`), after `splice`, the splice of a harness's
/// synced key (`splice`), and after `environment`, the reader of what its checkout's `.koyo/`
/// holds (`cloud::environment::reader`), in its container.
/// `release` is the Koyo release it came with, which it writes beside its socket with its build;
/// `own` the command that runs it. Call it before anything else in the process sets a logger or starts a
/// thread.
pub fn main(release: &str, own: Own, args: impl IntoIterator<Item = String>) -> ExitCode {
    let mut args = args.into_iter().peekable();
    if args.next_if(|first| first == "pipe").is_some() {
        return match moves::pipe::helper(release, args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&error),
        };
    }
    if args.next_if(|first| first == watch::WATCH).is_some() {
        return ended(watch::main(args));
    }
    if args.next_if(|first| first == cloud::worktrees::SPLICE).is_some() {
        return ended(splice::main(args));
    }
    if args.next_if(|first| first == cloud::environment::reader::READ).is_some() {
        return ended(cloud::environment::reader::main(args));
    }
    let config = match Config::from_args(release, own, args) {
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

/// How a command that isn't the service ended.
fn ended(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

fn fail(message: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "koyo-workspaced: {message}");
    ExitCode::FAILURE
}
