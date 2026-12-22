//! A host in a scratch folder, which `tests/phone` starts too: its data folder, the terminal
//! daemon, the agent host on its fake provider, the workspace service, told an Incus socket in
//! the folder where none listens, so it never prepares this machine's Incus, and the gateway on
//! loopback on a port the system picks, its front door passing the pool's devices' calls to each
//! daemon's forwarded socket and, on a Mac, to the app's control folder, where the Mac's app runs
//! once it's started (`mac`). Its gateway is asked on its own socket, as the Mac's app asks its
//! own. When it's dropped, every terminal its terminal daemon holds is ended with the daemon,
//! whichever test or device opened it, its other daemons are stopped, and its folder removed.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use koyo_daemon::DaemonDir;
use koyo_gateway_control::{DeviceId, GatewayDir, JoinCode};
use koyo_host::daemons::{All, Machine};
use koyo_place::Site;
use koyo_pool_api::local::{Client, Listening};
use koyo_workspace_control::{Key, WorktreeId};

#[path = "../../tests/support/daemons.rs"]
mod daemons;
#[path = "../../tests/support/login.rs"]
mod login;

/// The release this build of the host says it is, which the app's own matches.
pub const RELEASE: &str = env!("CARGO_PKG_VERSION");

pub type Failed = Box<dyn Error>;

pub struct Host {
    root: PathBuf,
    name: String,
    daemons: All,
}

impl Host {
    /// A host called `name` in `root`, emptied first, a `machine`, with all four daemons running,
    /// run by `program` (koyo-host) and `agent_host` (`script/agent-host`'s), its new worktrees in
    /// a folder of its own rather than the person's home.
    pub fn start(
        root: &Path,
        name: &str,
        (program, agent_host): (&Path, &Path),
        machine: Machine,
    ) -> Result<Host, Failed> {
        let host = Host::new(root, name, (program, agent_host), machine)?;
        host.start_workspace()?;
        host.worktrees_in(&host.root().join("w"))?;
        host.start_gateway(0)?;
        Ok(host)
    }

    /// The host [`start`](Host::start) starts with only its terminal daemon and agent host
    /// running: no workspace service, and no gateway.
    pub fn new(
        root: &Path,
        name: &str,
        (program, agent_host): (&Path, &Path),
        machine: Machine,
    ) -> Result<Host, Failed> {
        if root.exists() {
            std::fs::remove_dir_all(root)?;
        }
        std::fs::create_dir_all(root)?;
        let root = std::fs::canonicalize(root)?;
        let site = Site {
            incus: root.join("incus.sock"),
            ..Site::server()
        };
        let daemons = All::run_by(&root.join("d"), program, agent_host, &site, machine)?;
        let host = Host {
            root,
            name: name.to_owned(),
            daemons,
        };
        host.run(
            host.daemons.terminal().dir(),
            host.daemons.terminal().command().command(),
        )?;
        let dir = host.daemons.agent_host().dir();
        let mut agents = koyo_agent::client::host_command(agent_host, program, &[], dir);
        agents.env("KOYO_AGENT_PROVIDER", "fake");
        host.run(host.daemons.agent_host().dir(), agents)?;
        Ok(host)
    }

    pub fn start_workspace(&self) -> Result<(), Failed> {
        let workspace = self.daemons.workspace();
        self.run(workspace.dir(), workspace.command().command())
    }

    /// Starts the gateway, on loopback, on `port`, or on one the system picks for 0, on a home
    /// of its own in the host's folder, where the harnesses' files it keeps are: none of the
    /// person's. Its login shell is `sh` there, whose `PATH` holds none of the machine's
    /// harnesses ([`login::login_home`]).
    pub fn start_gateway(&self, port: u16) -> Result<(), Failed> {
        let gateway = self.gateway_dir();
        std::fs::create_dir_all(gateway.root())?;
        std::fs::write(gateway.settings(), format!(r#"{{"port": {port}}}"#))?;
        let home = self.root.join("h");
        login::login_home(&home)?;
        let mut command = self.daemons.gateway().command().command();
        command.args(["--network", "loopback", "--name", &self.name]);
        command
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("GEMINI_CLI_HOME", &home)
            .env("SHELL", "/bin/sh");
        self.run(self.daemons.gateway().dir(), command)
    }

    /// Stops the gateway, and with it every connection to its front door: the host is
    /// unreachable until it starts again.
    pub fn stop_gateway(&self) -> Result<(), Failed> {
        koyo_daemon::stop(self.daemons.gateway().dir(), |_| false)?;
        Ok(())
    }

    /// The host set up again, as remote access switched off and on sets it up: its gateway wiped
    /// and started again on `port`, the one it had, under a new key, a pool of one.
    pub fn set_up_again(&self, port: u16) -> Result<(), Failed> {
        self.stop_gateway()?;
        std::fs::remove_dir_all(self.gateway_dir().root())?;
        self.start_gateway(port)
    }

    /// A client of its gateway's own socket.
    pub fn gateway(&self) -> Result<Client, Failed> {
        let socket = koyo_daemon::connect(&self.gateway_dir().socket())?;
        Ok(Client::on(socket)?)
    }

    /// The port the gateway listens on.
    pub fn port(&self) -> Result<u16, Failed> {
        match self.gateway()?.status()?.listening {
            Listening::At(addresses) => Ok(addresses.first().ok_or("no address")?.port()),
            other => Err(format!("the gateway listens nowhere: {other:?}").into()),
        }
    }

    fn run(&self, dir: &DaemonDir, mut command: Command) -> Result<(), Failed> {
        std::fs::create_dir_all(dir.root())?;
        command.env("KOYO_DATA_DIR", self.data());
        koyo_daemon::start(dir, command)?;
        Ok(())
    }

    pub fn gateway_dir(&self) -> GatewayDir {
        self.daemons.gateway_dir()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What its terminal daemon logs.
    pub fn terminals_log(&self) -> PathBuf {
        self.daemons.terminal().dir().log()
    }

    /// Its data folder.
    pub fn data(&self) -> PathBuf {
        self.root.join("d")
    }

    /// The workspace service's folder: its socket, and the forwarded socket the gateway passes
    /// the pool's devices' calls of `koyo.workspace.v1` on to.
    pub fn workspace(&self) -> &DaemonDir {
        self.daemons.workspace().dir()
    }

    pub fn device(&self) -> Result<DeviceId, Failed> {
        Ok(self.gateway()?.status()?.device)
    }

    /// A code this host shows, good for `lifetime`: the code it showed before ends.
    pub fn code(&self, lifetime: Duration) -> Result<JoinCode, Failed> {
        let code = self.gateway()?.mint_code(lifetime)?;
        Ok(code.join_code())
    }

    /// A git repository called `name` in the host's folder, with one commit, added to its
    /// workspace service as the Mac's window adds one.
    pub fn project(&self, name: &str) -> Result<PathBuf, Failed> {
        let path = self.root.join(name);
        repository(&path)?;
        self.add_project(&path)?;
        Ok(path)
    }

    /// Has the host's Mac add the repository at `path` as a project.
    pub fn add_project(&self, path: &Path) -> Result<(), Failed> {
        self.local()?.add_project(path)?;
        Ok(())
    }

    /// Has the host make new worktrees in `dir`, a folder of the caller's: none in the person's
    /// home, where a host puts them unless told otherwise.
    pub fn worktrees_in(&self, dir: &Path) -> Result<(), Failed> {
        self.local()?.set_worktrees_dir(Some(dir))?;
        Ok(())
    }

    /// The id the host's workspace service knows the main checkout of the project at `project`
    /// by.
    pub fn checkout(&self, project: &Path) -> Result<WorktreeId, Failed> {
        let listed = self.local()?.worktrees(project)?.worktrees;
        (listed.into_iter())
            .find(|worktree| worktree.path == project)
            .map(|worktree| worktree.id)
            .ok_or_else(|| format!("{} lists no checkout of its own", project.display()).into())
    }

    /// What the project whose main checkout is `project` is known by on every host.
    pub fn key(&self, project: &Path) -> Result<Key, Failed> {
        let listed = self.local()?.projects()?;
        (listed.into_iter())
            .find(|listed| listed.path == project)
            .map(|listed| listed.key)
            .ok_or_else(|| format!("the host lists no project at {}", project.display()).into())
    }

    /// The workspace service, as the host's Mac calls it.
    pub fn local(&self) -> Result<koyo_workspace_control::Client, Failed> {
        let socket = self.workspace().socket();
        Ok(koyo_workspace_control::Client::on(koyo_daemon::connect(&socket)?, RELEASE)?)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        daemons::end_all(&self.daemons, self.daemons.agent_host().dir());
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A git repository at `path`, with one commit.
pub fn repository(path: &Path) -> Result<(), Failed> {
    std::fs::create_dir_all(path)?;
    git(path, &["init", "-q", "-b", "main"])?;
    git(
        path,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "start",
        ],
    )
}

/// Runs git in `path` with `words`.
pub fn git(path: &Path, words: &[&str]) -> Result<(), Failed> {
    let status = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(words)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("git {words:?} failed: {status}").into())
    }
}
