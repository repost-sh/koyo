//! Hosts on one Mac, as the hosts check makes them and the lane check's loopback hosts do
//! (`docs/remote.md` 13): a data folder's gateway on a loopback port of its own, as its settings
//! say, started and stopped as its daemon, never through the service manager; a host's terminal
//! daemon, agent host and workspace service started as this install runs them, and stopped again;
//! a project added on a host as a person there adds one; and a gateway joining another's pool with
//! a code the other mints.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use koyo_agent::protocol::methods::{ClientKind, HelloParams};
use koyo_gateway_control::{Client, GatewayDir};
use koyo_host::daemons::Daemon;
use koyo_term::OwnTerminals;
use koyo_workspace_control::{OwnWorkspace, Project, WorkspaceDir};

use super::super::stop_daemon;
use crate::blocking;
use crate::visual::Result;

/// How long a code a gateway mints lasts.
const CODE: Duration = Duration::from_secs(300);

/// A data folder, its gateway, the loopback port it listens on and what it's called in the pool.
pub(crate) struct Folder {
    pub(crate) data: PathBuf,
    pub(crate) gateway: GatewayDir,
    pub(crate) port: u16,
    pub(crate) name: String,
}

impl Folder {
    /// The data folder `data`'s gateway, called `name`, on `port`, or on a loopback port free now.
    pub(crate) fn at(data: &Path, name: &str, port: Option<u16>) -> Result<Folder> {
        let daemon = Daemon::gateway(data).map_err(|error| error.to_string())?;
        let port = port.map_or_else(free_port, Ok)?;
        Ok(Folder {
            data: data.to_owned(),
            gateway: GatewayDir::at(daemon.dir().root()),
            port,
            name: name.to_owned(),
        })
    }
}

/// A loopback port nothing listens on now.
fn free_port() -> Result<u16> {
    let free = TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr());
    Ok(free.map_err(|error| error.to_string())?.port())
}

/// The folder `dir`, emptied so nothing of an earlier run comes back.
pub(crate) fn emptied(dir: &Path) -> Result<PathBuf> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    Ok(dir.to_owned())
}

/// Starts `folder`'s gateway on loopback, on its port, as its settings say, on a home of its
/// own in its data folder, where the harnesses' files it keeps are: none of the person's. Its
/// login shell is `sh` there, whose `PATH` holds none of the machine's harnesses
/// ([`login_home`]). It takes the place of the gateway on no network an app on that folder
/// starts when none runs, as the job's does when remote access is switched on: that one is
/// stopped under the gateway's start lock, so the app's client starts no other in between.
pub(crate) fn start_gateway(folder: &Folder) -> Result<()> {
    let daemon = Daemon::gateway(&folder.data).map_err(|error| error.to_string())?;
    let root = folder.gateway.root();
    std::fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let settings = format!("{{\"port\": {}}}", folder.port);
    std::fs::write(folder.gateway.settings(), settings).map_err(|error| error.to_string())?;
    let home = folder.data.join("home");
    login_home(&home).map_err(|error| format!("{}'s home: {error}", folder.name))?;
    let mut command = daemon.command().command();
    command
        .env("HOME", &home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("GEMINI_CLI_HOME", &home)
        .env("SHELL", "/bin/sh");
    command.args(["--network", "loopback", "--name", &folder.name]);
    let dir = folder.gateway.daemon();
    let lock = std::fs::File::create(dir.start_lock()).map_err(|error| error.to_string())?;
    lock.lock().map_err(|error| error.to_string())?;
    stop_gateway(folder)?;
    koyo_daemon::start(&dir, command)
        .map_err(|error| format!("{}'s gateway didn't start: {error}", folder.name))
}

/// Makes `home` one whose login shell finds nothing of the machine's, as each gateway test's
/// home is (`koyo-gateway/tests/gateway`): `sh`'s login profile there sets the `PATH` to the
/// home's own `bin`, then `tools`, which holds `env` alone, which the login shell prints its
/// environment with. A gateway looks for the harnesses on that `PATH` (`docs/hosts.md` 5.2), so
/// it finds none of the person's, and runs none to ask its version.
fn login_home(home: &Path) -> std::io::Result<()> {
    for dir in ["bin", "tools"] {
        std::fs::create_dir_all(home.join(dir))?;
    }
    let env = home.join("tools/env");
    if std::fs::symlink_metadata(&env).is_err() {
        std::os::unix::fs::symlink("/usr/bin/env", &env)?;
    }
    std::fs::write(
        home.join(".profile"),
        "PATH=\"$HOME/bin:$HOME/tools\"\nexport PATH\n",
    )
}

/// Stops `folder`'s gateway, and returns once nothing listens on its socket.
pub(crate) fn stop_gateway(folder: &Folder) -> Result<()> {
    let dir = folder.gateway.clone();
    koyo_daemon::stop(&folder.gateway.daemon(), move |_| {
        Client::connect(&dir).and_then(Client::stop).is_ok()
    })
    .map_err(|error| format!("{}'s gateway didn't stop: {error}", folder.name))
}

/// The workspace service of the data folder `data`, as this install runs it.
fn workspace(data: &Path) -> Result<OwnWorkspace> {
    let daemon = Daemon::workspace(data).map_err(|error| error.to_string())?;
    let command = daemon.command();
    Ok(OwnWorkspace::new(WorkspaceDir::at(daemon.dir().root()), move || {
        command.command()
    }))
}

/// Starts the data folder `data`'s terminal daemon, agent host and workspace service, as this
/// install runs them, and returns once each answers.
pub(crate) fn start_daemons(data: &Path) -> Result<()> {
    let release = env!("CARGO_PKG_VERSION");
    let daemon = crate::terminals::own_daemon(data).map_err(|error| error.to_string())?;
    let terminals = OwnTerminals::new(daemon, release);
    (terminals.client.reach()).map_err(|error| format!("the terminal daemon didn't start: {error}"))?;
    let hello = HelloParams::new(ClientKind::App, release);
    blocking::in_test(|may| {
        let host = Daemon::agent_host(data, may).map_err(|error| error.to_string())?;
        (host.connect_or_start(&hello, may)).map(drop).map_err(|error| error.to_string())
    })
    .map_err(|error| format!("the agent host didn't start: {error}"))?;
    let workspace = workspace(data)?;
    (koyo_workspace_control::Client::over(workspace.connector(), release).projects())
        .map_err(|error| format!("the workspace service didn't start: {error}"))?;
    Ok(())
}

/// Adds the project the folder `root` is in to the data folder `data`'s workspace service, as a
/// person adds one in the Koyo that runs there (`docs/hosts.md` H1): the project as it lists it.
pub(crate) fn add_project(data: &Path, root: &Path) -> Result<Project> {
    let client = koyo_workspace_control::Client::over(workspace(data)?.connector(), env!("CARGO_PKG_VERSION"));
    let added = client.add_project(root).map_err(|error| {
        format!("{} didn't take {} as a project: {error}", data.display(), root.display())
    })?;
    Ok(added.project)
}

/// Stops the data folder `data`'s terminal daemon, workspace service and agent host, saying in
/// `said` what couldn't be.
pub(crate) fn stop_daemons(data: &Path, said: &mut Vec<String>) {
    match crate::terminals::own_daemon(data) {
        Ok(daemon) => {
            if let Err(error) = stop_daemon(daemon.dir()) {
                said.push(format!("couldn't stop the terminal daemon of {}: {error}", data.display()));
            }
        }
        Err(error) => said.push(format!("no terminal daemon of {}: {error}", data.display())),
    }
    stop_workspace(data, said);
    let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
    let dir = koyo_daemon::agent_host::dir(data);
    if let Err(error) = koyo_agent::client::stop_host(&dir, &hello) {
        said.push(format!("couldn't stop the agent host of {}: {error}", data.display()));
    }
}

/// Stops the data folder `data`'s workspace service, saying in `said` if it couldn't be.
pub(crate) fn stop_workspace(data: &Path, said: &mut Vec<String>) {
    if let Err(error) = workspace(data).and_then(|own| own.stop().map_err(|error| error.to_string())) {
        said.push(format!("couldn't stop the workspace service of {}: {error}", data.display()));
    }
}

/// `two`'s gateway joins `one`'s pool with a code `one`'s mints.
pub(crate) fn join(one: &Folder, two: &Folder, said: &mut Vec<String>) -> Result<()> {
    let code = (Client::connect(&one.gateway).and_then(|mut client| client.mint_code(CODE)))
        .map_err(|error| format!("{}'s gateway minted no code: {error}", one.name))?;
    (Client::connect(&two.gateway).and_then(|mut client| client.join(code.address, code.secret, false)))
        .map_err(|error| format!("{} didn't join: {error}", two.name))?;
    said.push(format!("{} joined {}'s pool with a code it minted", two.name, one.name));
    Ok(())
}
