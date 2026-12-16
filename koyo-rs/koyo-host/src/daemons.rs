//! The daemons of a data folder, and how each is started (`docs/remote.md` 7.4): the terminal
//! daemon, the workspace service and the gateway, each a command of Koyo's own program, run at
//! the path that stays the same across versions (`install::program`), and the agent host, a
//! program of its own beside it at such a path too (`install::beside`): no job names a version,
//! so an update flips the version that runs and restarts them, the jobs unchanged. Each says
//! its folder and its command once, for a client that starts it
//! when none runs (`koyo_daemon::connect_or_start`) and for a service manager that keeps it
//! running as a job alike ([`Daemon::job`]). A job has nothing of the environment of whoever
//! registers it, so it's told its data folder, which the daemon and what it runs find it by.
//! The four remote access keeps running are [`All`]. The gateway runs either way: a client starts
//! it on no network, and its job, remote access on, keeps it on Tailscale. It passes the pool's
//! devices' calls of each daemon's package to that daemon's forwarded socket, and on a Mac those
//! of the app's to the app's control folder too, which a server hasn't ([`Machine`]).

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use koyo_agent::client::{self, Client, ClientError};
use koyo_agent::methods::ClientKind;
use koyo_agent::own::OwnHost;
use koyo_app_api::rpc::control_folder;
use koyo_daemon::DaemonDir;
use koyo_daemon::service::{self, Job, Manager, Standing, System};
use koyo_gateway_control::GatewayDir;
use koyo_gateway_control::update::Daemon as Kept;
use koyo_place::Site;
use koyo_term_control::{DaemonCommand, TermDir};
use koyo_workspace_control::WorkspaceDir;

use crate::blocking::Blocking;
use crate::{Command, agent_host, install};

mod kept;
mod places;

/// Each daemon's folder in its data folder.
const TERMINAL_FOLDER: &str = "term";
const WORKSPACE_FOLDER: &str = "workspace";
const GATEWAY_FOLDER: &str = "gateway";

/// The variable that names the data folder.
const DATA_FOLDER_VARIABLE: &str = "KOYO_DATA_DIR";
/// The word that tells the agent host a service manager keeps it running: it doesn't end for
/// being idle.
const SERVICE: &str = "--service";
/// The word that gives the gateway the socket a package's calls are passed on to, as
/// `<package>=<socket>`.
const FORWARD: &str = "--forward";
/// The word that gives the workspace service the terminal daemon's socket.
const TERMINALS: &str = "--terminals";
/// The word that gives the workspace service the agent host's socket.
const AGENTS: &str = "--agents";
/// The word that gives the workspace service the gateway's folder.
const GATEWAY: &str = "--gateway";
/// The word that gives the workspace service the socket of the Incus it prepares for Cloud.
const INCUS: &str = "--incus";
/// What a client that starts the gateway adds, which its job hasn't: it's on no network, as
/// remote access is off while no job keeps it. Its job says nothing of the network, and has it on
/// Tailscale, the gateway's own default.
const ON_NO_NETWORK: [&str; 2] = ["--network", "none"];

/// The kind of machine a data folder's daemons run on, which says whether Koyo's app runs there:
/// a Mac's does, and its gateway passes the pool's devices' calls to the app's forwarded socket,
/// whether or not the app runs now; a server runs none, and its gateway offers no app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    Mac,
    Server,
}

impl Machine {
    /// This build's: a Mac on macOS, a server on Linux.
    pub const THIS: Machine = if cfg!(target_os = "macos") {
        Machine::Mac
    } else {
        Machine::Server
    };
}

/// A daemon of a data folder: where it keeps its files, and the command that runs it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Daemon {
    dir: DaemonDir,
    program: PathBuf,
    /// Its words, before the `--dir` starting it adds.
    arguments: Vec<String>,
    /// The words a client that starts it adds after those, which its job hasn't.
    started: Vec<String>,
    /// Its data folder, which its job is told.
    data: PathBuf,
    /// Whether it tells the service manager it's ready once it listens, as the terminal daemon
    /// does, which the jobs after its own wait for.
    notifies: bool,
    /// The daemons its job starts after, each once it's ready: the workspace service's, after
    /// the terminal daemon's, in which it runs a Cloud worktree's processes as its container
    /// starts.
    after: Vec<Daemon>,
}

impl Daemon {
    /// The terminal daemon of the data folder `data`: `koyo termd`.
    pub fn terminal(data: &Path) -> io::Result<Daemon> {
        Daemon::terminal_of(data, &program()?, &Site::server())
    }

    /// The agent host of the data folder `data`, its program found as `agent_host::program`
    /// says, told this program's path: what a chat runs for Koyo's tools, and a chat's CLI
    /// runs to report.
    pub fn agent_host(data: &Path, may: Blocking<'_>) -> io::Result<AgentHost> {
        AgentHost::of(data, &agent_host_program(may)?, &program()?, &Site::server())
    }

    /// The workspace service of the data folder `data`: `koyo workspace`, told where the
    /// terminal daemon of the same folder listens, which it reaches to run a Cloud worktree's
    /// processes and to stop what runs in a worktree it removes, where its agent host listens, which holds, hands over and forgets
    /// the chats of a worktree it moves, the folder of its gateway, through which a worktree it
    /// moves reaches another host, and the socket of this machine's Incus, which it prepares
    /// for Cloud on Linux.
    pub fn workspace(data: &Path) -> io::Result<Daemon> {
        Daemon::workspace_of(data, &program()?, &Site::server())
    }

    /// The gateway of the data folder `data`, `koyo gateway`, told the sockets it passes the
    /// pool's devices' calls on to, the forwarded sockets of the other three daemons of its data
    /// folder and, on this machine if it's a Mac, the app's: on no network as a client starts it,
    /// on Tailscale as its job runs it.
    pub fn gateway(data: &Path) -> io::Result<Daemon> {
        Daemon::gateway_of(data, &program()?, Machine::THIS)
    }

    /// The terminal daemon of the data folder `data` that Koyo's program `koyo` runs, told where
    /// its containers are, `site`.
    fn terminal_of(data: &Path, koyo: &Path, site: &Site) -> io::Result<Daemon> {
        let arguments = places::words(site)?;
        Ok(Daemon {
            notifies: true,
            ..Daemon::of_koyo(terminal_dir(data), data, koyo, Command::Termd, arguments)
        })
    }

    /// The workspace service of the data folder `data` that Koyo's program `koyo` runs, which
    /// prepares the Incus of `site`, starting once its terminal daemon is ready.
    fn workspace_of(data: &Path, koyo: &Path, site: &Site) -> io::Result<Daemon> {
        let terminals = terminal_dir(data).socket();
        let agents = koyo_daemon::agent_host::dir(data).socket();
        let gateway = GatewayDir::at(data.join(GATEWAY_FOLDER));
        let arguments = vec![
            TERMINALS.to_owned(),
            text(terminals.as_os_str())?.to_owned(),
            AGENTS.to_owned(),
            text(agents.as_os_str())?.to_owned(),
            GATEWAY.to_owned(),
            text(gateway.root().as_os_str())?.to_owned(),
            INCUS.to_owned(),
            text(site.incus.as_os_str())?.to_owned(),
        ];
        Ok(Daemon {
            after: vec![Daemon::terminal_of(data, koyo, site)?],
            ..Daemon::of_koyo(workspace_dir(data), data, koyo, Command::Workspace, arguments)
        })
    }

    /// The gateway of the data folder `data` that Koyo's program `koyo` runs on `machine`.
    fn gateway_of(data: &Path, koyo: &Path, machine: Machine) -> io::Result<Daemon> {
        let dir = GatewayDir::at(data.join(GATEWAY_FOLDER)).daemon();
        let mut forwards = vec![
            ("koyo.term.v1", terminal_dir(data).forwarded()),
            ("koyo.chat.v1", koyo_daemon::agent_host::dir(data).forwarded()),
            ("koyo.workspace.v1", workspace_dir(data).forwarded()),
        ];
        if machine == Machine::Mac {
            forwards.push(("koyo.app.v1", control_folder(data).forwarded()));
        }
        let mut arguments = Vec::new();
        for (package, socket) in forwards {
            arguments.push(FORWARD.to_owned());
            arguments.push(format!("{package}={}", text(socket.as_os_str())?));
        }
        Ok(Daemon {
            started: ON_NO_NETWORK.map(str::to_owned).to_vec(),
            ..Daemon::of_koyo(dir, data, koyo, Command::Gateway, arguments)
        })
    }

    /// The daemon in `dir` that Koyo's program `koyo` runs as `command`, with `arguments`, for
    /// the data folder `data`.
    fn of_koyo(
        dir: DaemonDir,
        data: &Path,
        koyo: &Path,
        command: Command,
        arguments: Vec<String>,
    ) -> Daemon {
        Daemon {
            dir,
            program: koyo.to_owned(),
            arguments: [command.word().to_owned()]
                .into_iter()
                .chain(arguments)
                .collect(),
            started: Vec::new(),
            data: data.to_owned(),
            notifies: false,
            after: Vec::new(),
        }
    }

    /// Its folder: its socket, its locks and its log.
    pub fn dir(&self) -> &DaemonDir {
        &self.dir
    }

    /// The command that starts it, under the environment of whoever starts it, whose data
    /// folder this is: its program and the words before the `--dir` starting it adds, as the
    /// clients that start a daemon take them (`OwnDaemon`, `koyo mcp`, `OwnGateway`).
    pub fn command(&self) -> DaemonCommand {
        DaemonCommand {
            program: self.program.clone(),
            args: [&self.arguments[..], &self.started[..]].concat(),
        }
    }

    /// Its job for this user's service manager (`koyo_daemon::service`): its command, given its
    /// data folder and nothing of the environment of whoever registers it, saying it's ready
    /// where it does, after the jobs of the daemons it starts after.
    pub fn job(&self) -> io::Result<Job> {
        let arguments: Vec<&str> = self.arguments.iter().map(String::as_str).collect();
        let environment = [(DATA_FOLDER_VARIABLE, self.data.as_os_str())];
        let mut job = Job::of(&self.dir, &self.program, &arguments, &environment)?;
        if self.notifies {
            job = job.notifying();
        }
        for daemon in &self.after {
            job = job.after(&daemon.job()?);
        }
        Ok(job)
    }

    /// Whether this user's service manager keeps it running: its job is registered there.
    pub fn kept(&self, _: Blocking<'_>) -> io::Result<bool> {
        service::registered(&self.dir, &System::of_this_user()?)
    }
}

/// The agent host of a data folder (`docs/chat.md` 4.1), which is started as `koyo_agent` says
/// (`client::host_command`): given only the environment it keeps, and told Koyo's program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentHost {
    dir: DaemonDir,
    data: PathBuf,
    program: PathBuf,
    koyo: PathBuf,
    /// The words that tell it where its containers are (`places::words`).
    places: Vec<String>,
}

impl AgentHost {
    /// The agent host of `data` whose program is `program`, for Koyo's program `koyo`, its
    /// containers those of `site`.
    fn of(data: &Path, program: &Path, koyo: &Path, site: &Site) -> io::Result<AgentHost> {
        Ok(AgentHost {
            dir: koyo_daemon::agent_host::dir(data),
            data: data.to_owned(),
            program: program.to_owned(),
            koyo: koyo.to_owned(),
            places: places::words(site)?,
        })
    }

    /// Its folder: its socket, its locks and its log.
    pub fn dir(&self) -> &DaemonDir {
        &self.dir
    }

    /// Its job for this user's service manager: the command that starts it with `--service`,
    /// given the environment it keeps, as whoever registers it has it, with its data folder.
    pub fn job(&self) -> io::Result<Job> {
        let command = client::host_command(&self.program, &self.koyo, &self.places, &self.dir);
        let mut arguments = (command.get_args())
            .map(text)
            .collect::<io::Result<Vec<_>>>()?;
        arguments.push(SERVICE);
        let mut environment = Vec::new();
        for (name, value) in command.get_envs() {
            if let Some(value) = value.filter(|_| name != DATA_FOLDER_VARIABLE) {
                environment.push((text(name)?, value));
            }
        }
        environment.push((DATA_FOLDER_VARIABLE, self.data.as_os_str()));
        Job::of(&self.dir, &self.program, &arguments, &environment)
    }

    /// This machine's host, which its session starts when none runs, replaces when an idle one
    /// of another build runs, and stops for good (`OwnHost`): the app's, of Koyo's `release`.
    pub fn own(&self, release: &str) -> io::Result<OwnHost> {
        let host = self.clone();
        OwnHost::new(self.dir.clone(), release, move || {
            client::host_command(&host.program, &host.koyo, &host.places, &host.dir)
        })
    }

    /// A client of it, of `kind` of Koyo's `release`, started if it isn't running: a client other
    /// than the app's, which neither replaces nor stops it.
    pub fn connect_or_start(
        &self,
        kind: ClientKind,
        release: &str,
        _: Blocking<'_>,
    ) -> Result<Client, ClientError> {
        let start = || client::host_command(&self.program, &self.koyo, &self.places, &self.dir);
        client::connect_or_start(&self.dir, start, kind, release)
    }
}

/// The four daemons of a data folder that remote access keeps running as jobs of this user's
/// service manager (`docs/remote.md` 7.4): the terminal daemon, the agent host, the workspace
/// service and the gateway, each named as an update names it ([`Kept`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct All {
    data: PathBuf,
    terminal: Daemon,
    agent_host: AgentHost,
    workspace: Daemon,
    gateway: Daemon,
}

impl All {
    /// The four, in the order they're started: the gateway last, as it forwards to the others.
    pub const ALL: [Kept; 4] = [Kept::Terminals, Kept::Chats, Kept::Workspace, Kept::Gateway];

    /// This install's, of its data folder, and this user's service manager, which keeps them. An
    /// error is why they can't be found, a sentence.
    pub fn of_this_user(may: Blocking<'_>) -> Result<(All, System), String> {
        let data = koyo_daemon::data_dir()
            .ok_or("Koyo can't tell where its data folder is: there's no home folder.")?;
        let daemons = All::of(&data, may).map_err(|error| format!("{error}."))?;
        let manager = System::of_this_user()
            .map_err(|error| format!("Koyo can't reach this user's service manager: {error}."))?;
        Ok((daemons, manager))
    }

    /// This install's, of the data folder `data`, on this machine's Incus and a server's layout.
    fn of(data: &Path, may: Blocking<'_>) -> io::Result<All> {
        let site = Site::server();
        All::run_by(data, &program()?, &agent_host_program(may)?, &site, Machine::THIS)
    }

    /// Those of the data folder `data` that Koyo's program `koyo` and the agent host's program
    /// `agent_host` run on `machine`, on the containers of `site`, whose Incus the workspace
    /// service prepares.
    pub fn run_by(
        data: &Path,
        koyo: &Path,
        agent_host: &Path,
        site: &Site,
        machine: Machine,
    ) -> io::Result<All> {
        Ok(All {
            data: data.to_owned(),
            terminal: Daemon::terminal_of(data, koyo, site)?,
            agent_host: AgentHost::of(data, agent_host, koyo, site)?,
            workspace: Daemon::workspace_of(data, koyo, site)?,
            gateway: Daemon::gateway_of(data, koyo, machine)?,
        })
    }

    pub fn terminal(&self) -> &Daemon {
        &self.terminal
    }

    pub fn agent_host(&self) -> &AgentHost {
        &self.agent_host
    }

    pub fn workspace(&self) -> &Daemon {
        &self.workspace
    }

    pub fn gateway(&self) -> &Daemon {
        &self.gateway
    }

    /// `daemon`'s folder: its socket, its locks and its log.
    pub fn dir(&self, daemon: Kept) -> &DaemonDir {
        match daemon {
            Kept::Terminals => self.terminal.dir(),
            Kept::Chats => self.agent_host.dir(),
            Kept::Workspace => self.workspace.dir(),
            Kept::Gateway => self.gateway.dir(),
        }
    }

    /// `daemon`'s job for this user's service manager.
    pub fn job(&self, daemon: Kept) -> io::Result<Job> {
        match daemon {
            Kept::Terminals => self.terminal.job(),
            Kept::Chats => self.agent_host.job(),
            Kept::Workspace => self.workspace.job(),
            Kept::Gateway => self.gateway.job(),
        }
    }

    /// Writes again each of the four daemons' jobs registered with `manager` as another program
    /// or release wrote it. On Linux the manager reads it again, and its daemon runs as it says
    /// from its next start, as an update's restart is: none is stopped or started here. On a Mac,
    /// launchd reads a job's list only as it loads it, so it's loaded again, which restarts its
    /// daemon: the terminal daemon's while it runs is left as it is, its terminals never ended
    /// unasked, and written again at a launch it doesn't run, or as remote access is switched.
    pub fn rewrite_stale(&self, manager: &impl Manager, _: Blocking<'_>) -> io::Result<()> {
        for daemon in All::ALL {
            let job = self.job(daemon)?;
            if job.standing(manager)? != Standing::Stale {
                continue;
            }
            #[cfg(target_os = "linux")]
            job.rewrite(manager)?;
            #[cfg(target_os = "macos")]
            if daemon != Kept::Terminals || !koyo_daemon::listening(self.dir(daemon)) {
                job.register(manager)?;
            }
        }
        Ok(())
    }

    /// The terminal daemon's folder, as its clients take it.
    pub fn terminals(&self) -> TermDir {
        TermDir::at(self.data.join(TERMINAL_FOLDER))
    }

    /// The gateway's folder, as its clients take it.
    pub fn gateway_dir(&self) -> GatewayDir {
        GatewayDir::at(self.data.join(GATEWAY_FOLDER))
    }
}

/// The terminal daemon's folder in the data folder `data`.
fn terminal_dir(data: &Path) -> DaemonDir {
    TermDir::at(data.join(TERMINAL_FOLDER)).daemon()
}

/// The workspace service's folder in the data folder `data`.
fn workspace_dir(data: &Path) -> DaemonDir {
    WorkspaceDir::at(data.join(WORKSPACE_FOLDER)).daemon()
}

/// The agent host's program, found as `agent_host::program` says, or why it can't be.
fn agent_host_program(may: Blocking<'_>) -> io::Result<PathBuf> {
    agent_host::program(may).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "Koyo's agent host isn't where Koyo keeps it",
        )
    })
}

/// This program's path that stays the same across versions, or why it can't be told.
fn program() -> io::Result<PathBuf> {
    install::program().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("Koyo can't tell where its own program is: {error}"),
        )
    })
}

/// Runs `switch` with the hang-up held off. A switch stops the terminal daemon, whose terminals
/// end, the one this command was typed in among them: their hang-up comes while the switch
/// runs and is let go, so the switch finishes, and what the command says after goes nowhere,
/// its writes to the terminal gone failing unheard.
pub(crate) fn through_hang_up<T>(switch: impl FnOnce() -> T) -> T {
    // SAFETY: `signal` takes a signal number and the system's own `SIG_IGN`, and touches no
    // memory of this process's.
    let before = unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
    let switched = switch();
    // SAFETY: as above, with the handler `signal` gave back.
    unsafe { libc::signal(libc::SIGHUP, before) };
    switched
}

/// `word` as UTF-8, or the error that says it isn't: a daemon's words are written into its job,
/// which holds text alone.
fn text(word: &OsStr) -> io::Result<&str> {
    word.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "a daemon can't be told {}, which isn't UTF-8",
                word.display()
            ),
        )
    })
}

#[cfg(test)]
mod tests;
