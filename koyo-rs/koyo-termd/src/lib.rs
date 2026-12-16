//! The terminal daemon: owns every terminal's process, keeps them while no window is open,
//! and serves the app, the MCP relay, other machines' clients and the phone as
//! `koyo.term.v1.TerminalService` (`proto/koyo/term/v1`).
//!
//! Run as `koyo-termd [--dir <folder>] [--foreground] [--incus <socket>] [--work <folder>]
//! [--home <folder>]`, or as `koyo termd ...` from the app's own executable, which is how the app
//! starts it: the folder defaults to the app's data folder (`KOYO_DATA_DIR`) plus `term`;
//! `--foreground` logs to stderr, not the file; the last three say where the machine's
//! containers are, a server's for each left out (`koyo_place::Site`).

mod claim;
mod connection;
mod contained;
pub mod holder;
mod host;
mod journal;
mod listen;
mod open;
mod outbound;
mod plain;
mod registry;
mod request;
mod resolve;
mod route;
mod server;
mod service;
mod session;
mod worktree;

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

pub use plain::skip_escape;

use koyo_daemon::service::Readiness;
use koyo_place::Site;
use koyo_term_control::TermDir;

use crate::host::Host;

/// Runs the daemon with `args` (what follows the program or subcommand name) until it's
/// stopped, as of Koyo's `release`, which the binary knows and tells every client. `koyo` is
/// the program the binary was started as, which runs a chat's CLI: the app's own executable,
/// as `koyo cli-chat`. Call it before anything else in the process sets a logger or starts a
/// thread.
pub fn main(
    args: impl IntoIterator<Item = String>,
    release: &'static str,
    koyo: PathBuf,
) -> ExitCode {
    let mut args = args.into_iter();
    let mut dir = None;
    let mut foreground = false;
    let mut site = Site::server();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dir" => dir = args.next().map(TermDir::at),
            "--foreground" => foreground = true,
            other => match site.take(other, &mut args) {
                Ok(true) => {}
                Ok(false) => {
                    return fail(&format!(
                        "unknown argument {other}; usage: koyo-termd [--dir <folder>] \
                         [--foreground] [--incus <socket>] [--work <folder>] [--home <folder>]"
                    ));
                }
                Err(message) => return fail(&message),
            },
        }
    }
    let Some(dir) = dir.or_else(TermDir::from_env) else {
        return fail("no data folder: set KOYO_DATA_DIR or pass --dir");
    };
    let Some(data_dir) = dir.data_dir().map(PathBuf::from) else {
        return fail("the terminal folder must be in a data folder, not at the root");
    };
    let Some(shell) = koyo_daemon::user_shell(std::env::var_os("SHELL")) else {
        return fail("no shell: SHELL is unset and the user database has none");
    };
    let folders = (data_dir, dir.root().to_path_buf());
    let host = Host::new(release, koyo, folders, shell, site.places());
    if std::env::var_os("GHOSTTY_VT_CACHE_DIR").is_none() {
        // SAFETY: called before the daemon starts any thread, as documented above.
        unsafe { std::env::set_var("GHOSTTY_VT_CACHE_DIR", dir.root().join("cache")) };
    }
    let readiness = Readiness::of(std::env::var_os(Readiness::VARIABLE));
    match listen::run(dir, (foreground, &readiness), host) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("{error}");
            fail(&error.to_string())
        }
    }
}

fn fail(message: &str) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "koyo-termd: {message}");
    ExitCode::FAILURE
}
