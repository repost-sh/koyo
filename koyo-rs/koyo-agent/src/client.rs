//! This machine's agent host, as its clients reach it (`docs/chat.md` 4.1): the files in its
//! folder (`koyo_daemon::agent_host`), the command that starts it, and connecting to it, starting
//! it on demand when none listens, as the terminal daemon is (`koyo_daemon`), or only when it
//! runs; on top of the client every device speaks (`koyo_chat_api::client`), re-exported here
//! whole.

use std::path::Path;
use std::process::Command;

use koyo_daemon::DaemonDir;
pub use koyo_chat_api::client::*;

use crate::methods::{ClientKind, Empty, Shutdown};

/// Whether the host in `dir` has its store, which it makes with the first chat.
pub fn has_store(dir: &DaemonDir) -> bool {
    dir.root().join("chats.sqlite").is_file()
}

/// What the host keeps of the environment it's started from (`docs/chat.md` 4.1): nothing of
/// whatever launched Koyo reaches the agents it runs, which get the login shell's (4.2).
const KEPT_ENVIRONMENT: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "LANG",
    "KOYO_DATA_DIR",
    "KOYO_LOG",
    "KOYO_AGENT_PROVIDER",
];

/// The command that starts the host executable `program` in `dir`, with only the environment
/// it needs, for the Koyo whose program is `koyo`: what a chat runs for Koyo's tools and a
/// chat's CLI runs to report. `places` are the words that tell it where its containers are
/// (`koyo_place::Site`), none for a server's. Starting it adds `--dir` (`koyo_daemon::start`).
pub fn host_command(
    program: &Path,
    koyo: &Path,
    places: &[String],
    dir: &DaemonDir,
) -> Command {
    let mut command = Command::new(program);
    command.arg("--koyo").arg(koyo).args(places);
    command.env_clear().current_dir(dir.root());
    for name in KEPT_ENVIRONMENT {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

/// A client of the host in `dir`, as a client of `kind` of Koyo's `release`, starting it with
/// `command` when none listens.
pub fn connect_or_start(
    dir: &DaemonDir,
    command: impl FnOnce() -> Command,
    kind: ClientKind,
    release: &str,
) -> Result<Client, ClientError> {
    let stream = koyo_daemon::connect_or_start(dir, command).map_err(ClientError::Offline)?;
    Client::on(stream, kind, release)
}

/// A client of the host in `dir` if one listens there, starting none: `None` when none does.
pub fn connect_if_running(
    dir: &DaemonDir,
    kind: ClientKind,
    release: &str,
) -> Result<Option<Client>, ClientError> {
    let Ok(stream) = koyo_daemon::connect(&dir.socket()) else {
        return Ok(None);
    };
    Client::on(stream, kind, release).map(Some)
}

/// Stops the host in `dir` so another build's can start in its place: asked to shut down when it
/// speaks this wire, else signalled, then killed if it doesn't stop (`koyo_daemon::stop`).
/// Returns once nothing listens in `dir`.
pub fn stop_host(dir: &DaemonDir, release: &str) -> Result<(), ClientError> {
    let ask = |stream| {
        Client::on(stream, ClientKind::App, release).is_ok_and(|client| {
            matches!(
                client.call::<Shutdown>(Empty {}),
                Ok(_) | Err(ClientError::Closed)
            )
        })
    };
    koyo_daemon::stop(dir, ask).map_err(ClientError::Io)
}
