//! Daemons the service manager keeps running (`docs/remote.md` 7.4): launchd on macOS, systemd's
//! user manager on Linux. A daemon's [`Job`] runs the daemon's own command in its folder. Once
//! registered, the manager starts it at login and again whenever it ends, and its clients start
//! and restart it through the manager (`connect_or_start`, `stop`): one a client spawned itself
//! would race the manager's and lose at the claim. A daemon with no job registered is started by
//! its clients, as when the service manager has no part in it. A job's label names its daemon
//! and its data folder ([`label`]), so every data folder has a set of jobs of its own.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};

use crate::{APP_ID, DaemonDir, connect, not_running, own_data_dir};

#[cfg(any(test, feature = "testing"))]
pub mod fake;
#[cfg(any(target_os = "macos", test))]
mod launchd;
mod ran;
mod ready;
#[cfg(any(target_os = "linux", test))]
mod systemd;
#[cfg(test)]
mod tests;

#[cfg(target_os = "macos")]
use launchd as platform;
#[cfg(target_os = "linux")]
use systemd as platform;

#[cfg(target_os = "macos")]
pub use launchd::{loaded_over_ssh, take_over};
pub use ready::Readiness;

/// How long a daemon its manager was told to start may take to listen.
const START_WAIT: Duration = Duration::from_secs(10);

/// What a daemon's job runs: the daemon's own command, told its folder with `--dir` and working
/// in it as `start` starts it, its stderr in its log, with the environment the registering
/// process gives it and no other. On Linux a job may start after others, each once its daemon
/// is ready, which it may say ([`Readiness`]); launchd starts a Mac's jobs in no order, and
/// hears no readiness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    label: String,
    /// The program, then its words.
    command: Vec<String>,
    folder: String,
    log: String,
    environment: Vec<(String, String)>,
    /// Whether its daemon tells the manager it's ready once it listens: a job after it waits
    /// for that, not only for its program to run.
    notifies: bool,
    /// The labels of the jobs it starts after, each started with it.
    after: Vec<String>,
}

impl Job {
    /// The job of the daemon in `dir`, which runs `program` with `arguments` and `--dir`, given
    /// `environment`. A path or a value that isn't UTF-8 is refused: neither a property list
    /// nor a unit file can hold one.
    pub fn of(
        dir: &DaemonDir,
        program: &Path,
        arguments: &[&str],
        environment: &[(&str, &OsStr)],
    ) -> io::Result<Job> {
        let folder = text(dir.root().as_os_str())?;
        let mut command = vec![text(program.as_os_str())?];
        command.extend(arguments.iter().map(|word| (*word).to_owned()));
        command.extend(["--dir".to_owned(), folder.clone()]);
        let environment = environment
            .iter()
            .map(|(name, value)| Ok(((*name).to_owned(), text(value)?)))
            .collect::<io::Result<_>>()?;
        Ok(Job {
            label: label(dir),
            command,
            folder,
            log: text(dir.log().as_os_str())?,
            environment,
            notifies: false,
            after: Vec::new(),
        })
    }

    /// This job, its daemon telling the manager it's ready once it listens ([`Readiness`]).
    #[must_use]
    pub fn notifying(self) -> Job {
        Job {
            notifies: true,
            ..self
        }
    }

    /// This job, started after `job` is, once its daemon is ready, and `job` started with it.
    #[must_use]
    pub fn after(mut self, job: &Job) -> Job {
        self.after.push(job.label.clone());
        self
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    /// Registers the job with `manager`, which starts it now, at every login from now on and
    /// again whenever it ends. A job registered already is written over and restarted, so it
    /// runs as this one says.
    pub fn register(&self, manager: &impl Manager) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        platform::register(self, manager)
    }

    /// How the job stands with `manager`: not registered, registered as another release wrote
    /// it, or as it is.
    pub fn standing(&self, manager: &impl Manager) -> io::Result<Standing> {
        platform::standing(self, manager)
    }

    /// Writes the job over the one registered, which another program or release wrote, for its
    /// daemon to run as it says from its next start; neither starts nor stops the daemon. An
    /// update on Linux, and a Mac's app as it launches, write their jobs so before the daemons
    /// restart.
    pub fn rewrite(&self, manager: &impl Manager) -> io::Result<()> {
        platform::rewrite(self, manager)
    }
}

/// How a job stands with its manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Unregistered,
    /// Registered, but not as the job is: as another release wrote it.
    Stale,
    /// Registered as the job is.
    Current,
}

/// `text` as UTF-8, or the error that says it isn't.
fn text(text: &OsStr) -> io::Result<String> {
    text.to_str().map(str::to_owned).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "a service job can't hold {}, which isn't UTF-8",
                text.display()
            ),
        )
    })
}

/// The label of the job of the daemon in `dir`: `codes.koyo.desktop.<daemon>` for the app's own
/// data folder (`own_data_dir`), else `codes.koyo.desktop.<hash>.<daemon>`, where `<hash>` is
/// the first 12 hex digits of a SHA-256 of the data folder's path. So every other folder, a dev
/// build's, a scratch folder or a test's, has jobs of its own. A daemon's folder is one of its
/// data folder's (`term`, `agents`, `workspace`, `gateway`).
pub fn label(dir: &DaemonDir) -> String {
    label_beside(dir, own_data_dir().as_deref())
}

/// [`label`], `own` being the app's own data folder.
fn label_beside(dir: &DaemonDir, own: Option<&Path>) -> String {
    let data: PathBuf = (dir.root().parent())
        .unwrap_or(dir.root())
        .components()
        .collect();
    if own.is_some_and(|own| own == data) {
        return format!("{APP_ID}.{}", dir.name);
    }
    let digest = Sha256::digest(data.as_os_str().as_bytes());
    let mut label = format!("{APP_ID}.");
    for byte in digest.iter().take(6) {
        let _ = write!(label, "{byte:02x}");
    }
    let _ = write!(label, ".{}", dir.name);
    label
}

/// Whether the daemon in `dir` has a job registered with `manager`: its file is where the
/// manager loads it from.
pub fn registered(dir: &DaemonDir, manager: &impl Manager) -> io::Result<bool> {
    platform::file(manager, &label(dir)).try_exists()
}

/// Has `manager` start the daemon in `dir`, whose job is registered, and returns once it listens.
pub fn start(dir: &DaemonDir, manager: &impl Manager) -> io::Result<()> {
    platform::start(&label(dir), manager)?;
    listening_within(dir, START_WAIT)
}

/// Has launchd load the job of the daemon in `dir`, which doesn't run, again, as its list says
/// now, which runs it: a list written again ([`Job::rewrite`]) is read only as its job loads.
/// Returns without waiting for it to listen, for a client to wait as it connects.
#[cfg(target_os = "macos")]
pub fn reload(dir: &DaemonDir, manager: &impl Manager) -> io::Result<()> {
    platform::restart(&label(dir), manager)
}

/// Has `manager` restart the daemon in `dir`, whose job is registered and which isn't this
/// process ([`OwnJob`]): the one running ends first, then the job's program starts again.
/// Returns once that one listens.
pub fn restart(dir: &DaemonDir, manager: &impl Manager) -> io::Result<()> {
    platform::restart(&label(dir), manager)?;
    listening_within(dir, START_WAIT)
}

/// Removes the job of the daemon in `dir`, which isn't this process ([`OwnJob`]), from
/// `manager`: the daemon stops, and nothing starts it again but its clients, as before it was
/// registered. Returns once it has stopped; nothing registered is nothing to do.
pub fn unregister(dir: &DaemonDir, manager: &impl Manager) -> io::Result<()> {
    platform::unregister(&label(dir), manager)
}

/// The job of the daemon this process is. What the manager does to it ends this process, so an
/// act on it is the process's last, nothing waits for the daemon to stop or listen again, and
/// whatever the process must say it says first. systemd is asked without waiting
/// (`--no-block`); launchd has no such form, and ends the process as it is asked. Another
/// daemon's job is [`restart`]ed and [`unregister`]ed by its folder, each waited for.
#[must_use = "a daemon's own job is restarted or taken away as its process's last act"]
#[derive(Debug, PartialEq, Eq)]
pub struct OwnJob {
    label: String,
}

impl OwnJob {
    /// The job of the daemon in `dir`, which this process is.
    pub fn of(dir: &DaemonDir) -> OwnJob {
        OwnJob { label: label(dir) }
    }

    /// Has `manager` restart the job: it ends this process, then runs the job's program again.
    pub fn restart(self, manager: &impl Manager) -> io::Result<()> {
        platform::restart_own(&self.label, manager)
    }

    /// Removes the job from `manager`, as the gateway does once it was removed from the pool:
    /// the job's file goes first, so nothing loads it again, then the manager lets the job go,
    /// which ends this process. Nothing registered is nothing to do.
    pub fn unregister(self, manager: &impl Manager) -> io::Result<()> {
        platform::unregister_own(&self.label, manager)
    }
}

/// Whether the daemon in `dir` runs as a background job of a Mac with nobody logged in at its
/// screen, as one registered over SSH then is (`docs/remote.md` 8.5): after a restart it runs
/// only once someone logs in over SSH. False for one at the screen's login, or one not
/// registered.
#[cfg(target_os = "macos")]
pub fn in_background(dir: &DaemonDir, manager: &impl Manager) -> io::Result<bool> {
    platform::in_background(&label(dir), manager)
}

/// Whether the daemon in `dir` runs as a background job of a Mac with nobody at its screen: never
/// on Linux, where lingering starts a user's jobs at boot (`docs/remote.md` 8.4).
#[cfg(target_os = "linux")]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same as a Mac's, which asks launchd"
)]
pub fn in_background(_: &DaemonDir, _: &impl Manager) -> io::Result<bool> {
    Ok(false)
}

/// Makes sure this user lingers, so the jobs `manager` keeps run with nobody logged in, on
/// Linux (`docs/remote.md` 7.4, 8.4): logind is asked whether they do, and to let them where the
/// system lets a user do that for themself. `None` once they do; else this user by name, whom
/// only an administrator can let linger, with `sudo loginctl enable-linger <user>`: until then
/// the jobs stop when they log out.
#[cfg(target_os = "linux")]
pub fn linger(manager: &impl Manager) -> io::Result<Option<String>> {
    platform::linger(manager)
}

/// Waits for the daemon in `dir` to listen, for `wait` at most.
fn listening_within(dir: &DaemonDir, wait: Duration) -> io::Result<()> {
    let until = Instant::now() + wait;
    loop {
        match connect(&dir.socket()) {
            Ok(_) => return Ok(()),
            Err(error) if !not_running(&error) => return Err(error),
            Err(_) if Instant::now() >= until => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "the daemon's job didn't start it; see {}",
                        dir.log().display()
                    ),
                ));
            }
            Err(_) => std::thread::park_timeout(Duration::from_millis(50)),
        }
    }
}

/// How a command of the manager's ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    /// Its exit code; `None` when a signal ended it.
    pub code: Option<i32>,
    /// What it wrote on its standard output.
    pub out: String,
    /// What it said on its standard error.
    pub said: String,
}

impl Ran {
    pub fn succeeded(&self) -> bool {
        self.code == Some(0)
    }
}

/// This user's service manager, as a job's operations reach it. [`System`] is the real one;
/// the tests drive a fake one, which records each command and answers as scripted.
pub trait Manager {
    /// The folder it loads this user's jobs from.
    fn jobs(&self) -> &Path;
    /// This user's id, which names launchd's domains.
    fn user(&self) -> u32;
    /// Runs its command, `launchctl` or `systemctl --user`, with `args`.
    fn run(&self, args: &[&OsStr]) -> io::Result<Ran>;
    /// Runs logind's command, `loginctl`, with `args`: on Linux, whether this user's manager runs
    /// with nobody logged in, which lingering lets it, is logind's to say (`linger`).
    fn logins(&self, args: &[&OsStr]) -> io::Result<Ran>;
}

/// Runs `manager`'s command with `args`, and fails with what it said unless it succeeded.
fn command(manager: &impl Manager, args: &[&OsStr]) -> io::Result<()> {
    let ran = manager.run(args)?;
    if ran.succeeded() {
        return Ok(());
    }
    let args: Vec<_> = args.iter().map(|arg| arg.display().to_string()).collect();
    let code = ran
        .code
        .map_or("a signal".to_owned(), |code| code.to_string());
    Err(io::Error::other(format!(
        "the service manager's {} ended with {code}: {}",
        args.join(" "),
        ran.said
    )))
}

/// This user's service manager: launchd, its jobs in `~/Library/LaunchAgents`, on macOS;
/// systemd's user manager, its units in `~/.config/systemd/user`, on Linux.
#[derive(Clone, Debug)]
pub struct System {
    jobs: PathBuf,
}

impl System {
    pub fn of_this_user() -> io::Result<System> {
        Ok(System {
            jobs: platform::jobs_folder()?,
        })
    }
}

impl Manager for System {
    fn jobs(&self) -> &Path {
        &self.jobs
    }

    fn user(&self) -> u32 {
        // SAFETY: `getuid` takes nothing, borrows nothing and always succeeds.
        unsafe { libc::getuid() }
    }

    fn run(&self, args: &[&OsStr]) -> io::Result<Ran> {
        let (program, first) = platform::COMMAND;
        let mut command = Command::new(program);
        command.args(first).args(args);
        ran::ran(&mut command, ran::ANSWERS_WITHIN).map_err(|error| ran::of(&command, &error))
    }

    fn logins(&self, args: &[&OsStr]) -> io::Result<Ran> {
        let mut command = Command::new("loginctl");
        command.args(args);
        ran::ran(&mut command, ran::ANSWERS_WITHIN).map_err(|error| ran::of(&command, &error))
    }
}

