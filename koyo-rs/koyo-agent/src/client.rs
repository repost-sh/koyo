//! This machine's agent host, as its clients reach it (`docs/chat.md` 4.1): the files in its
//! folder (`koyo_daemon::agent_host`), the command that starts it, and connecting to it, starting
//! it on demand when none listens, as the terminal daemon is (`koyo_daemon`), or only when it
//! runs; on top of the client every device speaks (`koyo_agent_wire::client`), re-exported here
//! whole.

use std::path::Path;
use std::process::Command;

use koyo_daemon::DaemonDir;
pub use koyo_agent_wire::client::*;

use crate::protocol::methods::{Empty, HelloParams, Method, Shutdown};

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

/// Connects to the host in `dir`, starting it with `command` when none listens, and says
/// `hello`.
pub fn connect_or_start(
    dir: &DaemonDir,
    command: impl FnOnce() -> Command,
    hello: &HelloParams,
) -> Result<Connected, ClientError> {
    Client::over(koyo_daemon::connect_or_start(dir, command)?, hello)
}

/// Says `hello` to the host in `dir` if one listens there, starting none: `None` when none
/// does. The hello says whom it met, of whatever protocol. Blocks like `Client::request`.
pub fn connect_if_running(
    dir: &DaemonDir,
    hello: &HelloParams,
) -> Result<Option<Connected>, ClientError> {
    let Ok(stream) = koyo_daemon::connect(&dir.socket()) else {
        return Ok(None);
    };
    Client::over(stream, hello).map(Some)
}

/// Asks the host in `dir`, after `hello`, for `M` if one listens there, starting none: `None`
/// when none does, as there's then nothing of it to ask about. Blocks like `Client::request`.
pub fn request_if_running<M: Method>(
    dir: &DaemonDir,
    hello: &HelloParams,
    params: &M::Params,
) -> Result<Option<M::Result>, ClientError> {
    let Some(connected) = connect_if_running(dir, hello)? else {
        return Ok(None);
    };
    connected.agreed()?.client.request::<M>(params).map(Some)
}

/// Stops the host in `dir` so another build's can start in its place: after `hello`, asked to
/// shut down, which a host of any protocol answers, else signalled, then killed if it doesn't
/// stop (`koyo_daemon::stop`). Returns once nothing listens in `dir`.
pub fn stop_host(dir: &DaemonDir, hello: &HelloParams) -> Result<(), ClientError> {
    let ask = |stream| {
        Client::over(stream, hello).is_ok_and(|connected| {
            matches!(
                connected.client.request::<Shutdown>(&Empty {}),
                Ok(_) | Err(ClientError::Closed)
            )
        })
    };
    Ok(koyo_daemon::stop(dir, ask)?)
}
