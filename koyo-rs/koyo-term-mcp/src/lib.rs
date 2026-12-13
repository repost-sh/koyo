//! `koyo mcp`: Koyo's MCP server (`docs/app-control.md`), for an agent to start over
//! stdio. It lists the app's tools and the terminals' (`docs/terminals.md` 8) as one server,
//! or, on a host with no app (`docs/remote.md` 7.3), the terminals' alone. App calls go to
//! the running app over its control socket, through the session's [`Backend`]; terminal calls
//! go to the daemon as a relay client, running where the agent runs so `current` means the
//! agent's worktree. In a Cloud worktree's container (`--in-container`) both go through the
//! container's door ([`Door`]), and it lists the app's tools a chat on a server is served.
//!
//! The handler, [`Server`], is the same whatever carries it: [`main`] serves it on stdin and
//! stdout with [`socket_backend`] and a [`Launcher`] for `app_launch`; the app can serve it
//! over Streamable HTTP with a backend onto its own control pipeline, and no launcher.

mod app;
mod backend;
mod contained;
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
use std::path::PathBuf;
use std::process::ExitCode;

use koyo_app_control::Endpoint;
use koyo_rpc::channel::Pipe;
use koyo_term_control::catalog::Scope;
use koyo_term_control::{CliChat, DaemonCommand, ErrorCode, OwnDaemon, ProtocolError, TermDir};

pub use backend::{Backend, Connect, NoticeSink};
pub use contained::{CHAT_ENV, Door};
pub use launch::{LAUNCH_WAIT, Launcher, Spawner};
use server::NoTools;
pub use server::{AppSide, Lists, Server, serve};
pub use socket::{door_backend, socket_backend};

/// How the server reaches the terminal daemon.
#[derive(Clone, Debug)]
pub enum Reach {
    /// The install's own, started when none runs.
    Own(OwnDaemon),
    /// One a service manager keeps running, at this socket: connected to, never started.
    Kept(PathBuf),
    /// The server's, through a container's door, held to the container's worktree.
    Door(Door),
}

impl Reach {
    /// What a session with the daemon is opened over: a pipe to it, opened now with the bytes
    /// of it read already; or why there's none, as the server says it to its client. A session
    /// ends with its pipe: the next call opens a session anew ([`Server`]).
    fn connect(&self) -> Result<Pipe, ProtocolError> {
        match self {
            Reach::Own(daemon) => daemon
                .connect()
                .map(Pipe::from)
                .map_err(|error| unreachable(&error)),
            Reach::Kept(socket) => koyo_daemon::connect(socket)
                .map(Pipe::from)
                .map_err(|error| {
                    if koyo_daemon::not_running(&error) {
                        not_running()
                    } else {
                        unreachable(&error)
                    }
                }),
            Reach::Door(door) => door
                .terminals()
                .map(|pipe| Pipe::from(pipe.stream).with_read(pipe.read)),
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

const USAGE: &str = "usage: koyo mcp [--scopes SCOPES] [--client NAME] [--chat]
                [--in-container --door PATH]

Serves Koyo as an MCP server over stdio: the running app's projects, worktrees, tabs,
panes, files, browser pages and settings, through its control socket, and the terminals of
the worktree it runs in. app_launch starts the app when it isn't running.
--scopes  what the client may do in the terminals, the scopes apart by commas (default
          terminal.read,terminal.write,terminal.manage; terminal.destructive also closes
          terminals whose program still runs). The app decides what the client may do in it.
--client  the name to call the app and the daemon as, instead of the one the MCP client
          gives in initialize
--chat    serve only the CLI of a chat Koyo runs in a terminal (KOYO_CLI_CHAT is set), and
          any other client a server with no tools: for a CLI that Koyo is installed in for
          all its sessions, as its chats' alone
--in-container  serve a chat in a Cloud worktree's container (KOYO_CHAT or KOYO_CLI_CHAT
          names it): its terminals and the window that acts for it, through the container's
          door at --door, and only what a chat on a server is served";

/// What the command line asks for.
#[derive(Debug, PartialEq)]
struct Options {
    grants: Vec<Scope>,
    client: Option<String>,
    /// Whether only a chat's CLI is served Koyo.
    chat: bool,
    /// The container's door, for a chat in a container.
    door: Option<PathBuf>,
}

/// Reads the arguments after `mcp`; `None` when they ask for the usage.
fn options(mut args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    let mut options = Options {
        grants: Scope::AGENT.to_vec(),
        client: None,
        chat: false,
        door: None,
    };
    let mut contained = false;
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
            "--in-container" => contained = true,
            "--door" => match args.next().filter(|path| !path.trim().is_empty()) {
                Some(path) => options.door = Some(PathBuf::from(path)),
                None => return Err("--door needs a path".to_owned()),
            },
            "-h" | "--help" => return Ok(None),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    match (contained, &options.door) {
        (true, None) => Err("--in-container needs the door's --door".to_owned()),
        (false, Some(_)) => Err("--door is the door of --in-container".to_owned()),
        _ => Ok(Some(options)),
    }
}

/// Runs the server of Koyo's `release` on stdin and stdout until the client goes, in an install
/// that has the app when `app`: then the app's tools are served beside the terminals', and
/// `app_launch` starts this executable as the app. The terminals are reached as `daemons` says
/// the install runs them, asked only when they're reached from here: in a container
/// (`--in-container`) both go through its door, whatever the install.
pub fn main(
    args: impl Iterator<Item = String>,
    daemons: impl FnOnce() -> io::Result<Daemons>,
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
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fail(&format!("couldn't start: {error}")),
    };
    let of_a_chat = std::env::var_os(CliChat::ENV).is_some();
    if options.chat && !of_a_chat {
        return ended(runtime.block_on(serve(NoTools { release }, rmcp::transport::stdio())));
    }
    let (daemon, app) = match reaches(options.door.clone(), daemons, app, release) {
        Ok(reaches) => reaches,
        Err(error) => return fail(&error),
    };
    let config = Config {
        daemon,
        grants: options.grants,
        cwd: std::env::current_dir().ok(),
        session: std::env::var("KOYO_AGENT_SESSION").ok(),
        client: options.client,
        release,
    };
    let server = Server::new(config, app);
    ended(runtime.block_on(serve(server, rmcp::transport::stdio())))
}

/// Where the terminals and the app are: through the container's `door`, for a chat in one;
/// else the terminal daemon of this machine's data folder, as `daemons` runs it, and the app
/// on its control socket when the install has it.
fn reaches(
    door: Option<PathBuf>,
    daemons: impl FnOnce() -> io::Result<Daemons>,
    app: bool,
    release: &'static str,
) -> Result<(Reach, Option<AppSide>), String> {
    if let Some(path) = door {
        let chat = Door::chat_from_env().ok_or_else(|| {
            format!("--in-container serves a chat, and neither {CHAT_ENV} nor {} names one", CliChat::ENV)
        })?;
        let (daemon, app) = Door::new(path, chat, release).reaches();
        return Ok((daemon, Some(app)));
    }
    let dir = TermDir::from_env()
        .ok_or_else(|| "there's no data folder to find the terminal daemon in".to_owned())?;
    let daemon = match daemons().map_err(|error| error.to_string())? {
        Daemons::Started(command) => Reach::Own(OwnDaemon::new(dir, command)),
        Daemons::Kept => Reach::Kept(dir.socket()),
    };
    let app = app.then(|| {
        let endpoint = Endpoint::from_env();
        AppSide {
            launcher: Some(Launcher::this_app(endpoint.clone())),
            connect: socket_backend(endpoint),
            lists: Lists::Every,
        }
    });
    Ok((daemon, app))
}

/// How the process ends once the server has.
fn ended(served: Result<(), String>) -> ExitCode {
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
                door: None,
            })
        );
        let door = read(&["--in-container", "--door", "/var/lib/koyo/agents/host.sock"]);
        assert_eq!(
            door.unwrap().unwrap().door.as_deref(),
            Some(std::path::Path::new("/var/lib/koyo/agents/host.sock"))
        );
        assert!(read(&["--in-container"]).is_err());
        assert!(read(&["--door", "/var/lib/koyo/agents/host.sock"]).is_err());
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
