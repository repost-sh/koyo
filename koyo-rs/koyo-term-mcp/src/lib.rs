//! `koyo mcp`: Koyo's MCP server (`docs/app-control.md`), for an agent to start over
//! stdio. It lists the app's tools and the terminals' (`docs/terminals.md` 8) as one server,
//! or, on a host with no app (`docs/remote.md` 7.3), the terminals' alone. App calls go to
//! the running app over its control socket, through the session's [`Backend`]; terminal calls
//! go to the daemon as a relay client, running where the agent runs so `current` means the
//! agent's worktree.
//!
//! The handler, [`Server`], is the same whatever carries it: [`main`] serves it on stdin and
//! stdout with [`socket_backend`] and a [`Launcher`] for `app_launch`; the app can serve it
//! over Streamable HTTP with a backend onto its own control pipeline, and no launcher.

mod app;
mod backend;
mod guide;
pub mod http;
mod launch;
mod resources;
mod server;
mod socket;
mod subscriptions;
mod tools;
mod watch;

use std::io::{self, Write as _};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::ExitCode;

use koyo_app_control::Endpoint;
use koyo_term_control::catalog::Scope;
use koyo_term_control::{CliChat, DaemonCommand, ErrorCode, OwnDaemon, ProtocolError, TermDir};

pub use backend::{Backend, Connect, NoticeSink};
pub use launch::{LAUNCH_WAIT, Launcher, Spawner};
use server::NoTools;
pub use server::{AppSide, Server, serve};
pub use socket::socket_backend;

/// How the server reaches the terminal daemon.
#[derive(Clone, Debug)]
pub enum Reach {
    /// The install's own, started when none runs.
    Own(OwnDaemon),
    /// One a service manager keeps running, at this socket: connected to, never started.
    Kept(PathBuf),
}

impl Reach {
    /// A connection to the daemon, or why there's none, as the server says it to its client.
    fn connect(&self) -> Result<UnixStream, ProtocolError> {
        match self {
            Reach::Own(daemon) => daemon.connect().map_err(|error| unreachable(&error)),
            Reach::Kept(socket) => koyo_daemon::connect(socket).map_err(|error| {
                if koyo_daemon::not_running(&error) {
                    not_running()
                } else {
                    unreachable(&error)
                }
            }),
        }
    }
}

/// The daemon couldn't be reached for `error`: something broke, which another try may get past.
fn unreachable(error: &dyn std::fmt::Display) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Internal,
        format!("the terminal daemon couldn't be reached: {error}"),
    )
    .retryable()
}

/// None runs of the daemon a service manager kept when this server started, which it only
/// connects to: remote access was turned off under it, or the manager is yet to start it again.
/// The server can't tell the two apart, so it says what gets the daemon running in both, the
/// person turning remote access on or a server started anew, which starts the daemon itself
/// once it's no longer kept; and as trying again alone never works in the first, it isn't
/// retryable.
fn not_running() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::AppNotRunning,
        "Koyo's terminals aren't running here, and this MCP server doesn't start them: they run \
         while remote access is on. Turn it on with `koyo remote on` and try again, or restart \
         this MCP server to have it start them.",
    )
}

/// How an install runs its daemons, which `koyo mcp` is told.
#[derive(Clone, Debug)]
pub enum Daemons {
    /// A client starts one when none runs, with this command for the terminal daemon.
    Started(DaemonCommand),
    /// A service manager keeps them running.
    Kept,
}

/// What the server needs to reach the daemon, and who its client is.
#[derive(Clone, Debug)]
pub struct Config {
    pub daemon: Reach,
    /// What the client may do in the terminals; the app decides its own scopes.
    pub grants: Vec<Scope>,
    /// Where the agent runs: the worktree `current` means.
    pub cwd: Option<PathBuf>,
    /// The agent's own session, when the app launched it.
    pub session: Option<String>,
    /// The name to call as, instead of the MCP client's own (`--client`).
    pub client: Option<String>,
    /// The release of Koyo the server came with, which it tells the daemon.
    pub release: &'static str,
}

const USAGE: &str =
    "usage: koyo mcp [--scopes terminal.read,terminal.write,...] [--client NAME] [--chat]

Serves Koyo as an MCP server over stdio: the running app's projects, worktrees, tabs,
panes, files, browser pages and settings, through its control socket, and the terminals of
the worktree it runs in. app_launch starts the app when it isn't running.
--scopes  what the client may do in the terminals (default terminal.read,terminal.write,
          terminal.manage; terminal.destructive also closes terminals whose program still
          runs). The app decides what the client may do in it.
--client  the name to call the app and the daemon as, instead of the one the MCP client
          gives in initialize
--chat    serve only the CLI of a chat Koyo runs in a terminal (KOYO_CLI_CHAT is set), and
          any other client a server with no tools: for a CLI that Koyo is installed in for
          all its sessions, as its chats' alone";

/// What the command line asks for.
#[derive(Debug, PartialEq)]
struct Options {
    grants: Vec<Scope>,
    client: Option<String>,
    /// Whether only a chat's CLI is served Koyo.
    chat: bool,
}

/// Reads the arguments after `mcp`; `None` when they ask for the usage.
fn options(mut args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    let mut options = Options {
        grants: Scope::AGENT.to_vec(),
        client: None,
        chat: false,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--scopes" => match args.next().as_deref().map(scopes) {
                Some(given) => options.grants = given?,
                None => return Err("--scopes needs a list".to_owned()),
            },
            "--client" => match args.next().filter(|name| !name.trim().is_empty()) {
                Some(name) => options.client = Some(name),
                None => return Err("--client needs a name".to_owned()),
            },
            "--chat" => options.chat = true,
            "-h" | "--help" => return Ok(None),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(Some(options))
}

/// Runs the server of Koyo's `release` on stdin and stdout until the client goes, in an install
/// whose daemons run as `daemons` say and that has the app when `app`: then the app's tools are
/// served beside the terminals', and `app_launch` starts this executable as the app.
pub fn main(
    args: impl Iterator<Item = String>,
    daemons: Daemons,
    app: bool,
    release: &'static str,
) -> ExitCode {
    let options = match options(args) {
        Ok(Some(options)) => options,
        Ok(None) => {
            let _ = writeln!(io::stderr(), "{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => return fail(&error),
    };
    let Some(dir) = TermDir::from_env() else {
        return fail("there's no data folder to find the terminal daemon in");
    };
    let daemon = match daemons {
        Daemons::Started(command) => Reach::Own(OwnDaemon::new(dir, command)),
        Daemons::Kept => Reach::Kept(dir.socket()),
    };
    let config = Config {
        daemon,
        grants: options.grants,
        cwd: std::env::current_dir().ok(),
        session: std::env::var("KOYO_AGENT_SESSION").ok(),
        client: options.client,
        release,
    };
    let app = app.then(|| {
        let endpoint = Endpoint::from_env();
        AppSide {
            launcher: Some(Launcher::this_app(endpoint.clone())),
            connect: socket_backend(endpoint),
        }
    });
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fail(&format!("couldn't start: {error}")),
    };
    let of_a_chat = std::env::var_os(CliChat::ENV).is_some();
    let served = if options.chat && !of_a_chat {
        runtime.block_on(serve(NoTools { release }, rmcp::transport::stdio()))
    } else {
        let server = Server::new(config, app);
        runtime.block_on(serve(server, rmcp::transport::stdio()))
    };
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

/// Scopes by name, `terminal.read` or `read`, separated by commas.
fn scopes(list: &str) -> Result<Vec<Scope>, String> {
    let all = [Scope::Read, Scope::Write, Scope::Manage, Scope::Destructive];
    (list
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty()))
    .map(|name| {
        (all.iter().copied())
            .find(|scope| {
                scope.name() == name || scope.name().strip_prefix("terminal.") == Some(name)
            })
            .ok_or_else(|| format!("there's no scope called {name}"))
    })
    .collect()
}

fn fail(message: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "koyo mcp: {message}");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_flag_names_the_caller() {
        let read = |args: &[&str]| options(args.iter().map(|arg| (*arg).to_owned()));
        let named = read(&["--client", "night-shift", "--scopes", "read"]).unwrap();
        assert_eq!(
            named,
            Some(Options {
                grants: vec![Scope::Read],
                client: Some("night-shift".to_owned()),
                chat: false,
            })
        );
        assert!(read(&["--chat"]).unwrap().unwrap().chat);
        assert_eq!(read(&[]).unwrap().unwrap().client, None);
        assert!(read(&["--client"]).is_err());
        assert!(read(&["--client", " "]).is_err());
        assert_eq!(read(&["--help"]), Ok(None));
    }

    #[test]
    fn a_daemon_a_service_manager_keeps_is_only_connected_to() {
        let dir = std::path::Path::new(env!("KOYO_TARGET_DIR")).join("mcp-kept");
        let _ = std::fs::remove_dir_all(&dir);
        let kept = Reach::Kept(dir.join("daemon.sock"));
        assert!(kept.connect().is_err());
        assert!(!dir.exists(), "nothing was started, nor its folder made");
    }

    #[test]
    fn scopes_are_read_by_either_name() {
        assert_eq!(
            scopes("read, terminal.write,destructive").unwrap(),
            [Scope::Read, Scope::Write, Scope::Destructive]
        );
        assert!(scopes("everything").is_err());
    }
}
