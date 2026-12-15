//! A service manager for the tests, this crate's and those of the crates whose daemons it keeps
//! (`testing`): each command it's given is recorded, and answered as launchd on a Mac and
//! systemd on Linux would, from a model of either: whether someone is at the screen, which jobs
//! are loaded where, and the daemons of the jobs it's told it can run ([`Fake::running`]), run
//! as the test says ([`Runs`]). Which jobs it loaded is kept in a folder, so a fake of another
//! process over the same folders, as a command typed in a terminal runs, is the same manager.
//! Asked by the daemon of a job, a command that ends that daemon and waits for it ends the one
//! asking, as the manager ends the job's processes: launchd's `bootout` and `kickstart -k`,
//! systemd's `restart`. Asked with `--no-block`, systemd answers first. logind's `loginctl` says
//! whether the user lingers, and lets them when asked as the test says ([`Linger`]). What a test
//! does as a job is registered, before the manager loads it, it says ([`Fake::on_registering`]).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::JoinHandle;

use super::{Manager, Ran, label, registered};
use crate::{DaemonDir, bind, connect, start, stop};

/// The user the fake's domains are named after.
pub const USER: u32 = 501;

/// A folder of its own for the test `name`, empty.
#[cfg(test)]
pub(crate) fn scratch(name: &str) -> PathBuf {
    let root = Path::new(env!("KOYO_TARGET_DIR"))
        .join("test-paths")
        .join(format!("service-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

/// Whether the user lingers, as the fake's logind has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linger {
    Already,
    /// Not yet, and the user may let themself.
    OnAsking,
    /// Not, and only an administrator can let them.
    ByAdministrator,
}

/// How the fake runs a job's daemon.
pub enum Runs {
    /// The daemon `Command` starts, as a client starts one.
    Daemon(Command),
    /// A socket that listens while the job runs, and is gone once it ends, for a daemon nothing
    /// talks to: its build, daemon `version`, written beside it first, as a daemon writes its
    /// own before it listens.
    Socket(u32),
}

/// What a test does as the job of a daemon is registered, given the daemon's folder.
type Registering = Box<dyn Fn(&DaemonDir)>;

/// A job the fake can run: its daemon's folder, and how.
struct Runnable {
    dir: DaemonDir,
    runs: Runs,
}

pub struct Fake {
    jobs: PathBuf,
    /// A file for each job loaded, named by its label, holding the launchd domain it's loaded
    /// into: bootstrapped into launchd, or enabled in systemd, which has no domain.
    loaded: PathBuf,
    runnable: BTreeMap<String, Runnable>,
    /// The sockets of the jobs run as one, while they run.
    listening: RefCell<BTreeMap<String, UnixListener>>,
    /// The daemons started and not yet ended, each until it says it listens.
    starting: RefCell<BTreeMap<String, JoinHandle<io::Result<()>>>>,
    ran: RefCell<Vec<String>>,
    /// Whether someone is logged in at the screen, whose launchd domain is there.
    screen: Cell<bool>,
    linger: Cell<Linger>,
    /// Whether it's asked by the daemon of a job, which letting the job go ends.
    asked_by_its_daemon: bool,
    /// What the test does as the job of a daemon it can run is registered.
    registering: RefCell<Option<Registering>>,
}

impl Fake {
    /// A manager whose jobs are in `jobs`, which keeps the jobs it loaded in `loaded`, with
    /// someone at the screen or not, and the user lingering.
    pub fn new(jobs: impl Into<PathBuf>, loaded: impl Into<PathBuf>, screen: bool) -> Fake {
        Fake {
            jobs: jobs.into(),
            loaded: loaded.into(),
            runnable: BTreeMap::new(),
            listening: RefCell::default(),
            starting: RefCell::default(),
            ran: RefCell::default(),
            screen: Cell::new(screen),
            linger: Cell::new(Linger::Already),
            asked_by_its_daemon: false,
            registering: RefCell::default(),
        }
    }

    /// One that runs the daemon in `dir` as `runs` says whenever it runs the daemon's job. A
    /// daemon is started as launchd and systemd start one, without waiting for it to listen:
    /// whoever asked waits for its socket, as `service` does.
    #[must_use]
    pub fn running(mut self, dir: &DaemonDir, runs: Runs) -> Fake {
        let runnable = Runnable {
            dir: dir.clone(),
            runs,
        };
        self.runnable.insert(label(dir), runnable);
        self
    }

    /// One asked by the daemon of the job it lets go: the process that asks ends there, and
    /// hears no answer.
    #[must_use]
    pub fn asked_by_its_daemon(mut self) -> Fake {
        self.asked_by_its_daemon = true;
        self
    }

    /// Has someone log in at the screen, or log out of it: with nobody there, launchd has no
    /// screen's domain, and a job registered goes into the user's own, as over SSH.
    pub fn at_the_screen(&self, screen: bool) {
        self.screen.set(screen);
    }

    /// Has `hook` run, given the daemon's folder, each time the job of a daemon it can run is
    /// registered, before it's loaded: where a client of the daemon could come in between.
    pub fn on_registering(&self, hook: impl Fn(&DaemonDir) + 'static) {
        *self.registering.borrow_mut() = Some(Box::new(hook));
    }

    /// Has the user linger as `linger` says.
    pub fn lingering(&self, linger: Linger) {
        self.linger.set(linger);
    }

    /// The commands it was given since this was last asked, each one line.
    pub fn ran(&self) -> Vec<String> {
        self.ran.take()
    }

    /// The jobs loaded, in order: `<domain>/<label>` each, or a systemd job's label alone.
    pub fn loaded(&self) -> Vec<String> {
        let mut loaded: Vec<String> = (fs::read_dir(&self.loaded).into_iter().flatten().flatten())
            .map(|entry| {
                let label = entry.file_name().to_string_lossy().into_owned();
                match fs::read_to_string(entry.path()) {
                    Ok(domain) if !domain.is_empty() => format!("{domain}/{label}"),
                    _ => label,
                }
            })
            .collect();
        loaded.sort();
        loaded
    }

    /// Ends the daemon of every job it can run, loaded or not.
    pub fn end_all(&self) {
        for label in self.runnable.keys() {
            let _ = self.end(label);
        }
    }

    /// The answer to `args`, launchd's or systemd's: 112 for the screen's domain with nobody at
    /// the screen, 113 for a job launchd doesn't have, 5 for one it has already, 125 for a
    /// domain that can't be loaded into, 1 for a daemon that didn't start or end.
    fn answer(&self, args: &[&str]) -> i32 {
        let screen = format!("gui/{USER}");
        match args {
            ["print", domain] if *domain == screen => {
                if self.screen.get() {
                    0
                } else {
                    112
                }
            }
            ["print", target] if self.is_loaded(target) => 0,
            ["bootstrap", domain, file] => {
                if *domain == screen && !self.screen.get() {
                    return 125;
                }
                let label = Path::new(file).file_stem().map(OsStr::to_string_lossy);
                let label = label.unwrap_or_default();
                self.registering(&label);
                if !self.load(domain, &label) {
                    return 5;
                }
                code(self.run_job(&label))
            }
            ["bootout", target] if self.is_loaded(target) => {
                self.unload(labelled(target));
                code(self.end(labelled(target)))
            }
            ["kickstart", target] if self.is_loaded(target) => code(self.run_job(labelled(target))),
            ["kickstart", "-k", target] if self.is_loaded(target) => code(self.rerun(target)),
            ["print" | "bootout" | "kickstart", ..] => 113,
            ["enable", unit] => {
                self.registering(labelled(unit));
                self.load("", labelled(unit));
                0
            }
            ["start", unit] => code(self.run_job(labelled(unit))),
            ["restart", unit] | ["--no-block", "restart", unit] => code(self.rerun(unit)),
            ["disable", "--now", unit] => {
                self.unload(labelled(unit));
                code(self.end(labelled(unit)))
            }
            ["--no-block", "stop", unit] => code(self.end(labelled(unit))),
            _ => 0,
        }
    }

    /// Runs what the test does as the job `label` is registered, if it can run it.
    fn registering(&self, label: &str) {
        if let (Some(hook), Some(job)) = (&*self.registering.borrow(), self.runnable.get(label)) {
            hook(&job.dir);
        }
    }

    /// Whether `target`, `<domain>/<label>`, is loaded.
    fn is_loaded(&self, target: &str) -> bool {
        let Some((domain, label)) = target.rsplit_once('/') else {
            return false;
        };
        fs::read_to_string(self.loaded.join(label)).is_ok_and(|loaded| loaded == domain)
    }

    /// Loads the job `label` into `domain`; false when it was loaded already.
    fn load(&self, domain: &str, label: &str) -> bool {
        let marker = fs::create_dir_all(&self.loaded).and_then(|()| {
            (OpenOptions::new().write(true).create_new(true)).open(self.loaded.join(label))
        });
        marker
            .and_then(|mut marker| marker.write_all(domain.as_bytes()))
            .is_ok()
    }

    /// Lets the job `label` go.
    fn unload(&self, label: &str) {
        let _ = fs::remove_file(self.loaded.join(label));
    }

    /// Lets go of each job it can run that is loaded and whose file is gone. A daemon that takes
    /// its own job away, as a removed gateway does, deletes the file and then has this user's
    /// manager let the job go, which for a daemon of the tests' is the system's, not the fake:
    /// so the fake lets it go before it answers the next command.
    fn forget_taken_away(&self) -> io::Result<()> {
        for (label, job) in &self.runnable {
            if self.loaded.join(label).exists() && !registered(&job.dir, self)? {
                self.unload(label);
            }
        }
        Ok(())
    }

    /// Runs the daemon of the job `label` it can run, unless it runs already.
    fn run_job(&self, label: &str) -> io::Result<()> {
        let Some(job) = self.runnable.get(label) else {
            return Ok(());
        };
        let starting = self.starting.borrow_mut().remove(label);
        match starting {
            Some(started) if !started.is_finished() => {
                self.starting.borrow_mut().insert(label.to_owned(), started);
                return Ok(());
            }
            Some(started) => drop(started.join()),
            None => {}
        }
        if connect(&job.dir.socket()).is_ok() {
            return Ok(());
        }
        fs::create_dir_all(job.dir.root())?;
        match &job.runs {
            Runs::Daemon(command) => {
                let (dir, command) = (job.dir.clone(), clone(command));
                let started = std::thread::spawn(move || start(&dir, command));
                self.starting.borrow_mut().insert(label.to_owned(), started);
            }
            Runs::Socket(version) => {
                fs::write(job.dir.version(), format!("daemon {version}\n"))?;
                let _ = fs::remove_file(job.dir.socket());
                let listener = bind(&job.dir.socket())?;
                (self.listening.borrow_mut()).insert(label.to_owned(), listener);
            }
        }
        Ok(())
    }

    /// Ends the daemon of the job `target` names and runs it again.
    fn rerun(&self, target: &str) -> io::Result<()> {
        let label = labelled(target);
        self.end(label).and_then(|()| self.run_job(label))
    }

    /// Ends the daemon of the job `label` it can run, if it runs, once it listens if it was
    /// starting.
    fn end(&self, label: &str) -> io::Result<()> {
        let Some(job) = self.runnable.get(label) else {
            return Ok(());
        };
        let starting = self.starting.borrow_mut().remove(label);
        if let Some(started) = starting {
            drop(started.join());
        }
        match &job.runs {
            Runs::Daemon(_) => stop(&job.dir, |_| false),
            Runs::Socket(_) => {
                self.listening.borrow_mut().remove(label);
                let _ = fs::remove_file(job.dir.socket());
                Ok(())
            }
        }
    }
}

impl Manager for Fake {
    fn jobs(&self) -> &Path {
        &self.jobs
    }

    fn user(&self) -> u32 {
        USER
    }

    fn run(&self, args: &[&OsStr]) -> io::Result<Ran> {
        let words: Vec<String> = (args.iter())
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        self.ran.borrow_mut().push(words.join(" "));
        self.forget_taken_away()?;
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let code = self.answer(&words);
        let ends_the_asker = matches!(
            words.as_slice(),
            ["bootout" | "restart", _] | ["kickstart", "-k", _]
        );
        if self.asked_by_its_daemon && ends_the_asker {
            return Err(io::Error::other("the daemon that asked has ended"));
        }
        Ok(Ran {
            code: Some(code),
            out: String::new(),
            said: format!("the fake service manager answered {code}"),
        })
    }

    fn logins(&self, args: &[&OsStr]) -> io::Result<Ran> {
        let words: Vec<String> = (args.iter())
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        self.ran
            .borrow_mut()
            .push(format!("loginctl {}", words.join(" ")));
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let user = USER.to_string();
        let linger = self.linger.get();
        let (code, out) = match words.as_slice() {
            ["show-user", named, "--property=Linger", "--value"] if *named == user => (
                0,
                if linger == Linger::Already {
                    "yes"
                } else {
                    "no"
                },
            ),
            ["--no-ask-password", "enable-linger"] if linger != Linger::ByAdministrator => {
                self.linger.set(Linger::Already);
                (0, "")
            }
            _ => (1, ""),
        };
        Ok(Ran {
            code: Some(code),
            out: out.to_owned(),
            said: format!("the fake logind answered {code}"),
        })
    }
}

/// A command's exit code, for what it did.
fn code(did: io::Result<()>) -> i32 {
    did.map_or(1, |()| 0)
}

/// The label a launchd target (`gui/501/<label>`) or a systemd unit (`<label>.service`) names.
fn labelled(target: &str) -> &str {
    let label = target.rsplit('/').next().unwrap_or(target);
    label.strip_suffix(".service").unwrap_or(label)
}

/// A command like `command`, to run once more: a `Command` is used up by its spawn.
fn clone(command: &Command) -> Command {
    let mut copy = Command::new(command.get_program());
    copy.args(command.get_args());
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => copy.env(name, value),
            None => copy.env_remove(name),
        };
    }
    copy
}
