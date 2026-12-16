//! Switching remote access on and off: the four daemons' jobs registered with the service manager,
//! which keeps them running, or none, the daemons then started by their clients as with no remote
//! access. A daemon a client started is stopped before its job is registered, or the job's would
//! find it holding the daemon's claim, both under the daemon's start lock, which a client holds to
//! start one, so none starts another in between; a job removed stops its daemon. Either way the
//! terminal daemon's terminals end, so a switch that would end some names them and does nothing,
//! unless it's told it may. On a Mac, the jobs loaded over SSH with nobody at the screen are the
//! app's to take over once it's opened there.

use std::fs::File;
use std::io;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use koyo_agent::client::stop_host;
use koyo_daemon::service::{self, Job, Manager, OwnJob, Standing, System};
use koyo_gateway_control::local::{Client, Status as GatewayStatus};
use koyo_gateway_control::update::Daemon;
use koyo_gateway_control::{GatewayDir, own};
use koyo_term_control::{ClientKind, Connection, Hello, OwnDaemon, Status};

use super::{OFF, Remote};
use crate::blocking::Blocking;
use crate::daemons::{All, through_hang_up};

/// How long the gateway of a device removed may take to take its own job away.
const GATEWAY_GONE: Duration = Duration::from_secs(10);

/// What the gateway's command does once its gateway was removed from the pool: this host's remote
/// access is off, so the gateway's job is taken away, from inside the job's own process, its last
/// act, and the manager doesn't start it again. Its key, its pool and the pool's records are gone
/// with it: its clients start it again on no network, a device of its own with none of them, the
/// pool's accounts among them. The other three daemons' jobs stay, so nothing running here ends for
/// an act on another device; the next `koyo remote off` or `on` sees to them. A gateway a client
/// started has no job, which is nothing to take away.
pub fn removed(dir: &GatewayDir, _: Blocking<'_>) -> io::Result<()> {
    OwnJob::of(&dir.daemon()).unregister(&System::of_this_user()?)
}

/// Whether remote access is on: off, or on with what the gateway says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    On(GatewayStatus),
}

/// Remote access, switched on: what the gateway says of itself, and, on Linux where only an
/// administrator can let this user linger, the user by name: the daemons stop once they log out. A
/// Mac has no lingering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct On {
    pub status: GatewayStatus,
    pub until_logout: Option<String>,
}

/// A terminal whose process runs here, which an act would end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub name: String,
    /// Where its shell is, as it last said.
    pub cwd: PathBuf,
}

/// Why an act that may end the terminals running here wasn't done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It would end these, and wasn't told it may.
    TerminalsRun(Vec<Running>),
    /// Why it couldn't, a sentence.
    Failed(String),
}

impl From<String> for Refused {
    fn from(sentence: String) -> Refused {
        Refused::Failed(sentence)
    }
}

impl<M: Manager> Remote<'_, M> {
    /// Whether remote access is on: the gateway's job is registered. A host removed from the
    /// pool has its gateway's job taken away and is off, though the other three's stay
    /// registered until it's turned off or on again.
    pub(super) fn is_on(&self, may: Blocking<'_>) -> Result<bool, String> {
        self.registered(Daemon::Gateway, may)
    }

    /// Whether remote access is on, and what the gateway says of itself when it is.
    pub fn state(&self, may: Blocking<'_>) -> Result<State, String> {
        if !self.is_on(may)? {
            return Ok(State::Off);
        }
        let status = (self.started_gateway(may)?.status()).map_err(|failure| unanswered(&failure))?;
        Ok(State::On(status))
    }

    /// Turns remote access on, registering what of the four daemons' jobs is missing, or as another
    /// program or release wrote it, a Mac's install of this build kept first (`install::mac`), and
    /// says what the gateway says of itself, where it listens among it. On Linux it makes sure this
    /// user lingers, so the daemons run once they log out, and says whether they do: where only an
    /// administrator can let them, remote access is on all the same, for as long as the user is
    /// logged in. Refused while terminals run that it would end, unless `end_terminals`.
    pub fn switch_on(&self, end_terminals: bool, may: Blocking<'_>) -> Result<On, Refused> {
        #[cfg(target_os = "macos")]
        crate::install::mac::keep(self.release, may)?;
        let mut registering = Vec::new();
        for daemon in All::ALL {
            let standing = (self.job(daemon)?.standing(self.manager))
                .map_err(|error| cant(daemon, &error))?;
            if standing != Standing::Current {
                registering.push((daemon, standing));
            }
        }
        let other_builds = self.other_builds(&registering);
        let ending = (registering.iter().map(|(daemon, _)| daemon)).chain(&other_builds);
        if ending.into_iter().any(|daemon| *daemon == Daemon::Terminals) {
            self.terminals_may_end(end_terminals, may)?;
        }
        #[cfg(target_os = "linux")]
        let until_logout = service::linger(self.manager).map_err(|error| {
            format!("Koyo can't tell whether it keeps running here after you log out: {error}.")
        })?;
        #[cfg(target_os = "macos")]
        let until_logout = None;
        through_hang_up(|| self.keep(&registering, may))?;
        through_hang_up(|| self.restart(&other_builds))?;
        let status = (self.started_gateway(may)?.status()).map_err(|failure| unanswered(&failure))?;
        Ok(On {
            status,
            until_logout,
        })
    }

    /// Turns remote access off: each daemon's job is removed, which stops the daemon. Refused
    /// while terminals run, unless `end_terminals`.
    pub fn switch_off(&self, end_terminals: bool, may: Blocking<'_>) -> Result<(), Refused> {
        if self.registered(Daemon::Terminals, may)? {
            self.terminals_may_end(end_terminals, may)?;
        }
        let all: Vec<Daemon> = All::ALL.into_iter().rev().collect();
        Ok(through_hang_up(|| self.unregister(&all))?)
    }

    /// Keeps a Mac to one set of jobs, the app's at the screen: the four daemons' jobs loaded over
    /// SSH with nobody at the screen move to the screen's login, where they read the Keychain.
    /// Their daemons restart; the terminal daemon's terminals end with it, so it's refused while
    /// some run, unless `end_terminals`. Whether any moved.
    #[cfg(target_os = "macos")]
    pub fn take_over(&self, end_terminals: bool, may: Blocking<'_>) -> Result<bool, Refused> {
        crate::install::mac::keep(self.release, may)?;
        let jobs = (All::ALL.into_iter())
            .map(|daemon| (self.daemons.job(daemon)).map_err(|error| cant(daemon, &error)))
            .collect::<Result<Vec<_>, String>>()?;
        let loaded = |error: io::Error| {
            format!("Koyo can't tell how its daemons' jobs were loaded: {error}.")
        };
        let over_ssh = service::loaded_over_ssh(&jobs, self.manager).map_err(loaded)?;
        if over_ssh.is_empty() {
            return Ok(false);
        }
        let terminal = service::label(self.daemons.dir(Daemon::Terminals));
        if over_ssh.iter().any(|job| job.label() == terminal) {
            self.terminals_may_end(end_terminals, may)?;
        }
        service::take_over(&jobs, self.manager).map_err(|error| {
            format!("The service manager failed to move Koyo's daemons' jobs: {error}.")
        })?;
        Ok(true)
    }

    /// Turns remote access off once this device was removed from the pool, whose gateway takes
    /// its own job away as it ends (`koyo gateway`): the other three daemons' jobs are removed,
    /// and the gateway's is waited for.
    pub(super) fn off_once_removed(&self, may: Blocking<'_>) -> Result<(), String> {
        let others = [Daemon::Workspace, Daemon::Chats, Daemon::Terminals];
        through_hang_up(|| self.unregister(&others))?;
        let until = Instant::now() + GATEWAY_GONE;
        while self.registered(Daemon::Gateway, may)? {
            if Instant::now() >= until {
                return Err(format!(
                    "Koyo's gateway didn't take its job away; see {}.",
                    self.daemons.gateway_dir().log().display()
                ));
            }
            std::thread::park_timeout(Duration::from_millis(50));
        }
        Ok(())
    }

    /// Removes the jobs of `which`, which stops their daemons.
    fn unregister(&self, which: &[Daemon]) -> Result<(), String> {
        for daemon in which.iter().copied() {
            service::unregister(self.daemons.dir(daemon), self.manager)
                .map_err(|error| cant(daemon, &error))?;
        }
        Ok(())
    }

    /// Has the manager keep the four daemons: each of `registering` registered, one missing given
    /// over to its job ([`Self::give_over`]), one another release wrote written over, which
    /// restarts its daemon as this one says; then all four started, once each listens.
    fn keep(&self, registering: &[(Daemon, Standing)], may: Blocking<'_>) -> Result<(), String> {
        for (daemon, standing) in registering.iter().copied() {
            if standing == Standing::Unregistered {
                self.give_over(daemon, may)?;
            } else {
                self.register(daemon)?;
            }
        }
        for daemon in All::ALL {
            (service::start(self.daemons.dir(daemon), self.manager))
                .map_err(|error| cant(daemon, &error))?;
        }
        Ok(())
    }

    /// Stops `daemon` if a client started it and registers its job, one step under the daemon's
    /// start lock, as a client holds it to start the daemon: a client that starts it meanwhile
    /// waits, then finds the job and has the manager start it, and never one of its own that the
    /// job's would find holding the daemon's claim.
    fn give_over(&self, daemon: Daemon, may: Blocking<'_>) -> Result<(), String> {
        let dir = self.daemons.dir(daemon);
        let held = std::fs::create_dir_all(dir.root())
            .and_then(|()| File::create(dir.start_lock()))
            .and_then(|lock| lock.lock().map(|()| lock));
        let _start = held.map_err(|error| {
            format!("Koyo can't hold {}'s start: {error}.", All::name(daemon))
        })?;
        self.stop(daemon, may)?;
        self.register(daemon)
    }

    /// The daemons, of those whose jobs `registering` leaves as they are, that run another build:
    /// a `koyo install` of this one writes their jobs again and leaves them running, and the
    /// gateway of another build speaks another wire altogether.
    fn other_builds(&self, registering: &[(Daemon, Standing)]) -> Vec<Daemon> {
        (All::ALL.into_iter())
            .filter(|daemon| !registering.iter().any(|(kept, _)| kept == daemon))
            .filter(|daemon| {
                let dir = self.daemons.dir(*daemon);
                koyo_daemon::listening(dir)
                    && koyo_daemon::other_build(dir, All::version(*daemon)).is_some()
            })
            .collect()
    }

    /// Has the manager restart each of `daemons`, in the order they're started, so each runs
    /// this build as its job says.
    fn restart(&self, daemons: &[Daemon]) -> Result<(), String> {
        for daemon in daemons {
            (service::restart(self.daemons.dir(*daemon), self.manager))
                .map_err(|error| cant(*daemon, &error))?;
        }
        Ok(())
    }

    /// Registers `daemon`'s job, which starts its daemon, or restarts it as the job says.
    fn register(&self, daemon: Daemon) -> Result<(), String> {
        (self.job(daemon)?.register(self.manager)).map_err(|error| cant(daemon, &error))
    }

    /// `daemon`'s job, as this release writes it.
    fn job(&self, daemon: Daemon) -> Result<Job, String> {
        (self.daemons.job(daemon)).map_err(|error| cant(daemon, &error))
    }

    /// A client of the gateway when remote access is on; else the sentence that says it's off.
    pub(super) fn gateway_client(&self, may: Blocking<'_>) -> Result<Client, String> {
        if !self.is_on(may)? {
            return Err(OFF.to_owned());
        }
        self.started_gateway(may)
    }

    /// A connection to the gateway's hosts socket, through which another host's services are
    /// called, when remote access is on; else the sentence that says it's off.
    pub(super) fn hosts_socket(&self, may: Blocking<'_>) -> Result<UnixStream, String> {
        if !self.is_on(may)? {
            return Err(OFF.to_owned());
        }
        self.start_gateway(may)?;
        let hosts = self.daemons.gateway_dir().hosts();
        koyo_daemon::connect(&hosts).map_err(|error| unanswered(&error))
    }

    /// A client of the gateway, whose job is registered ([`Self::start_gateway`]).
    fn started_gateway(&self, may: Blocking<'_>) -> Result<Client, String> {
        self.start_gateway(may)?;
        let dir = self.daemons.gateway_dir();
        koyo_gateway_control::connect(&dir).map_err(|error| unanswered(&error))
    }

    /// Has the manager start the gateway, whose job is registered, when it isn't running, as
    /// after a restart of a Mac with nobody at its screen.
    fn start_gateway(&self, _: Blocking<'_>) -> Result<(), String> {
        service::start(self.daemons.dir(Daemon::Gateway), self.manager)
            .map_err(|error| unanswered(&error))
    }

    /// Nothing, when the act ends no terminal or `end_terminals` lets it; else the terminals
    /// it would end.
    pub(super) fn terminals_may_end(
        &self,
        end_terminals: bool,
        may: Blocking<'_>,
    ) -> Result<(), Refused> {
        if end_terminals {
            return Ok(());
        }
        let running = self.running_terminals(may)?;
        if running.is_empty() {
            Ok(())
        } else {
            Err(Refused::TerminalsRun(running))
        }
    }

    /// The terminals whose process runs, of the terminal daemon if it's running, asked in a
    /// session on the one connection that found it running.
    pub fn running_terminals(&self, _: Blocking<'_>) -> Result<Vec<Running>, String> {
        let unread = |error: &dyn std::fmt::Display| {
            format!("Koyo can't tell which terminals are running here: {error}.")
        };
        let stream = match koyo_daemon::connect(&self.daemons.terminals().socket()) {
            Ok(stream) => stream,
            Err(error) if koyo_daemon::not_running(&error) => return Ok(Vec::new()),
            Err(error) => return Err(unread(&error)),
        };
        let (connection, _) =
            Connection::on(stream, &self.terminal_hello()).map_err(|error| unread(&error))?;
        let terminals = (connection.list_terminals(None, &[])).map_err(|error| unread(&error))?;
        Ok((terminals.into_iter())
            .map(|terminal| terminal.record)
            .filter(|record| record.status != Status::Exited)
            .map(|record| Running {
                name: record.name,
                cwd: record.cwd,
            })
            .collect())
    }

    /// Whether `daemon`'s job is registered.
    fn registered(&self, daemon: Daemon, _: Blocking<'_>) -> Result<bool, String> {
        (service::registered(self.daemons.dir(daemon), self.manager))
            .map_err(|error| cant(daemon, &error))
    }

    /// Stops `daemon` if a client started it, as it's stopped for another build's to start.
    fn stop(&self, daemon: Daemon, _: Blocking<'_>) -> Result<(), String> {
        let stopped = match daemon {
            Daemon::Terminals => OwnDaemon::stop(&self.daemons.terminals(), &self.terminal_hello())
                .map_err(|error| error.to_string()),
            Daemon::Chats => {
                stop_host(self.daemons.agent_host().dir(), self.release)
                    .map_err(|error| error.to_string())
            }
            Daemon::Workspace => koyo_daemon::stop(self.daemons.workspace().dir(), |_| false)
                .map_err(|error| error.to_string()),
            Daemon::Gateway => {
                own::stop(&self.daemons.gateway_dir()).map_err(|error| error.to_string())
            }
        };
        stopped.map_err(|error| format!("Koyo can't stop {}: {error}.", All::name(daemon)))
    }

    fn terminal_hello(&self) -> Hello {
        Hello::new(ClientKind::Cli, "koyo remote", self.release)
    }
}

/// Why the service manager couldn't do what was asked of `daemon`.
fn cant(daemon: Daemon, error: &io::Error) -> String {
    format!(
        "The service manager failed with {}'s job: {error}.",
        All::name(daemon)
    )
}

/// What's said when the gateway didn't answer, as `error` says.
fn unanswered(error: &dyn std::fmt::Display) -> String {
    format!("Koyo's gateway didn't answer: {error}.")
}
