//! Running `git`: one process per command, in a fixed environment, where its checkout is
//! (`docs/cloud.md` 3.3): this machine, or the checkout's container, where it runs plain as
//! `koyo` (`there`); its output read as text.

mod there;

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime};

use koyo_place::Place;

use crate::relay::relay;
pub(crate) use there::There;

pub type Result<T> = std::result::Result<T, GitError>;

/// A git command that could not run or exited unsuccessfully.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitError {
    /// What went wrong, in git's own words when it said any.
    pub message: String,
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GitError {}

impl GitError {
    /// A request git was never asked to carry out, because it could not succeed.
    pub(crate) fn refused(message: impl Into<String>) -> Self {
        GitError {
            message: message.into(),
        }
    }
}

/// A git command run in `dir`, where its checkout is.
pub(crate) struct Git {
    runner: Runner,
    /// Where it runs, as the log says it: the folder, and the container it's in.
    at: String,
    line: String,
}

/// Where a command runs: a process of this machine's, or Koyo's own exec in a container.
enum Runner {
    Here(Command),
    There(There),
}

/// The environment every git command runs with, wherever it runs: git's messages in English,
/// which its errors are read in, no lock taken only to refresh the index, and no prompt.
const ENVIRONMENT: [(&str, &str); 3] = [
    ("LC_ALL", "C"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_TERMINAL_PROMPT", "0"),
];

/// How a command ended, and what it printed and said.
pub(crate) struct Ended {
    pub status: Status,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// A command's exit status: a process's here, or the one Incus says for a process in a
/// container, 128 and the signal's number for one a signal killed.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Status {
    Here(ExitStatus),
    There(i32),
}

impl Status {
    pub(crate) fn success(self) -> bool {
        match self {
            Status::Here(status) => status.success(),
            Status::There(code) => code == 0,
        }
    }

    pub(crate) fn code(self) -> Option<i32> {
        match self {
            Status::Here(status) => status.code(),
            Status::There(code) => Some(code),
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Status::Here(status) => status.fmt(f),
            Status::There(code) => write!(f, "exit status: {code}"),
        }
    }
}

impl From<Output> for Ended {
    fn from(output: Output) -> Ended {
        Ended {
            status: Status::Here(output.status),
            stdout: output.stdout,
            stderr: output.stderr,
        }
    }
}

/// What serving a connection came to: how the command ended, and what it said with whether what
/// it printed was all passed on, or that its streams weren't there to relay.
type Served = (Status, Result<(io::Result<()>, String)>);

/// Where programs are looked for: a person's `PATH`, then where they're usually installed, as an
/// app started from the Finder has little of a `PATH`. Git's hooks run with it too.
fn search_path() -> &'static OsString {
    static SEARCH: OnceLock<OsString> = OnceLock::new();
    SEARCH.get_or_init(|| {
        let path = std::env::var_os("PATH");
        let listed = path.iter().flat_map(std::env::split_paths);
        let usual = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
        std::env::join_paths(listed.chain(usual)).unwrap_or_default()
    })
}

/// The program `name` where it's first found on the [`search_path`], in its folders named by an
/// absolute path: a relative one would be looked in from wherever this process works. A program
/// is run by its path, not looked up by its name as it starts: with a `PATH` of its own to look
/// in, the standard library starts a named one by forking the app, whose child runs the app's
/// own `atfork` handlers before it becomes the program. The app holds the browser engine, and a
/// fork taken while one of the engine's threads held a lock left that child waiting on it for
/// good, the thread that asked for git with it (`docs/native-pages.md` 11). By its path it's
/// spawned, with no copy of the app in between.
fn installed(name: &str) -> Option<PathBuf> {
    std::env::split_paths(search_path())
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|program| program.is_file())
}

/// A program as it's installed: where it's found on the [`search_path`], and that file as it is
/// there, so that one installed over it, or found first in its place, tells apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Installed {
    path: PathBuf,
    inode: u64,
    len: u64,
    modified: Option<SystemTime>,
}

impl Installed {
    /// The git installed now; none where none is found.
    pub(crate) fn git() -> Option<Installed> {
        let path = installed("git")?;
        let file = std::fs::metadata(&path).ok()?;
        Some(Installed {
            inode: file.ino(),
            len: file.len(),
            modified: file.modified().ok(),
            path,
        })
    }
}

impl Git {
    /// The GitHub CLI in place of git, run in `dir` on this machine, where it's installed.
    pub(crate) fn github_cli(dir: &Path) -> Result<Self> {
        let Some(gh) = installed("gh") else {
            return Err(GitError::refused("The GitHub CLI isn't installed."));
        };
        let mut command = Command::new(gh);
        command
            .current_dir(dir)
            .stdin(Stdio::null())
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1");
        Ok(Git {
            runner: Runner::Here(command),
            at: dir.display().to_string(),
            line: "gh".into(),
        })
    }

    /// Git in `dir`, in `place`: here, the git installed found on the [`search_path`]; in a
    /// container, the base's, run plain as `koyo` in `dir` ([`There`]).
    pub fn at(place: &Place, dir: &Path) -> Self {
        let (runner, at) = match place {
            Place::Here => (Runner::Here(here(dir)), dir.display().to_string()),
            Place::Container(container) => {
                let mut there = There::new(container, vec!["git".to_owned()], spelled(dir));
                for (key, value) in ENVIRONMENT {
                    there.env(key, OsStr::new(value));
                }
                let at = format!("{} in the container {}", dir.display(), container.name());
                (Runner::There(there), at)
            }
        };
        Git {
            runner,
            at,
            line: "git".into(),
        }
    }

    /// Sets `key` to `value` in the command's environment.
    pub(crate) fn env(mut self, key: &str, value: impl AsRef<OsStr>) -> Self {
        match &mut self.runner {
            Runner::Here(command) => {
                command.env(key, value);
            }
            Runner::There(there) => there.env(key, value.as_ref()),
        }
        self
    }

    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        let arg = arg.as_ref();
        self.line.push(' ');
        self.line.push_str(&arg.to_string_lossy());
        match &mut self.runner {
            Runner::Here(command) => {
                command.arg(arg);
            }
            Runner::There(there) => there.arg(arg),
        }
        self
    }

    pub fn args<I: IntoIterator<Item = A>, A: AsRef<OsStr>>(self, args: I) -> Self {
        args.into_iter().fold(self, Git::arg)
    }

    /// Runs the command and returns what it printed.
    pub fn read(mut self) -> Result<String> {
        let ended = self.output()?;
        self.answer(&ended)
    }

    /// Runs a query that exits with 1 when it finds nothing, like `config --get-regexp` or
    /// `rev-parse --verify --quiet`: what it printed, or `None` when it found nothing.
    pub(crate) fn find(mut self) -> Result<Option<String>> {
        let ended = self.output()?;
        if ended.status.code() == Some(1) {
            return Ok(None);
        }
        self.answer(&ended).map(Some)
    }

    /// Runs a query that exits with 1 when its answer is no, as `merge-tree --write-tree` does
    /// when the merge conflicts: whether it said yes, and what it printed either way.
    pub(crate) fn answered(mut self) -> Result<(bool, String)> {
        let ended = self.output()?;
        if ended.status.code() == Some(1) {
            return Ok((false, String::from_utf8_lossy(&ended.stdout).into_owned()));
        }
        self.answer(&ended).map(|printed| (true, printed))
    }

    /// Runs the command as one end of a connection ([`relay`]): it reads what comes from `input`
    /// and what it prints goes to `output` as it comes, until it has ended and `input` has too.
    pub(crate) fn serve(
        mut self,
        input: impl Read + Send,
        output: impl Write + Send,
    ) -> Result<()> {
        let started = Instant::now();
        let served = match &mut self.runner {
            Runner::Here(command) => serve_here(command, input, output),
            Runner::There(there) => there.serve(input, output),
        };
        self.ran(served.as_ref().map(|(status, _)| *status), started);
        let (status, forwarded) = served.map_err(|error| could_not_run(&error))?;
        let (sent, told) = forwarded?;
        if !status.success() {
            return Err(self.failed(status, &told));
        }
        sent.map_err(|error| GitError::refused(format!("Couldn't pass on what git sent: {error}")))
    }

    /// Runs the command for its effect.
    pub fn run(self) -> Result<()> {
        self.read().map(drop)
    }

    /// Runs a query whose answer is its exit status, like `show-ref --verify --quiet`.
    pub fn succeeds(mut self) -> Result<bool> {
        let started = Instant::now();
        let status = match &mut self.runner {
            Runner::Here(command) => (command.stdout(Stdio::null()).stderr(Stdio::null()))
                .status()
                .map(Status::Here)
                .map_err(|error| error.to_string()),
            Runner::There(there) => there.output().map(|ended| ended.status),
        };
        self.ran(status.as_ref().copied(), started);
        Ok(status.map_err(|error| could_not_run(&error))?.success())
    }

    /// Runs a query that prints nothing and fails when there is no answer, like
    /// `config --get`, returning the answer if there is one.
    pub fn read_optional(self) -> Option<String> {
        self.read()
            .ok()
            .map(|out| out.trim().to_owned())
            .filter(|out| !out.is_empty())
    }

    /// Runs the command to its end, with what it printed and said.
    fn output(&mut self) -> Result<Ended> {
        let started = Instant::now();
        let ended = match &mut self.runner {
            Runner::Here(command) => (command.output())
                .map(Ended::from)
                .map_err(|error| error.to_string()),
            Runner::There(there) => there.output(),
        };
        self.ran(ended.as_ref().map(|ended| ended.status), started);
        ended.map_err(|error| could_not_run(&error))
    }

    /// What the command printed, when `ended` says it succeeded; else its error.
    fn answer(&self, ended: &Ended) -> Result<String> {
        if ended.status.success() {
            return Ok(String::from_utf8_lossy(&ended.stdout).into_owned());
        }
        Err(self.failed(ended.status, &String::from_utf8_lossy(&ended.stderr)))
    }

    /// Notes in the log how the command, `started` then, ended, or that it couldn't start.
    fn ran(&self, ended: std::result::Result<Status, &String>, started: Instant) {
        let (line, at, took) = (&self.line, &self.at, started.elapsed());
        match ended {
            Ok(status) => log::debug!("`{line}` in {at}: {status} after {took:.1?}"),
            Err(error) => log::debug!("`{line}` in {at} couldn't start: {error}"),
        }
    }

    /// The error of the command, which ended with `status` after saying `stderr`: git's own
    /// words, less its hints and its `fatal:` and `error:`, or that it failed when it said none.
    fn failed(&self, status: Status, stderr: &str) -> GitError {
        let message = stderr
            .lines()
            .filter(|line| !line.starts_with("hint: "))
            .map(|line| {
                line.trim_start_matches("fatal: ")
                    .trim_start_matches("error: ")
            })
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned();
        GitError {
            message: if message.is_empty() {
                format!("`{}` failed with {status}", self.line)
            } else {
                message
            },
        }
    }
}

/// Git in `dir` on this machine: the one installed found on the [`search_path`], which its hooks
/// run with too, in [`ENVIRONMENT`], reading nothing.
fn here(dir: &Path) -> Command {
    static GIT: OnceLock<PathBuf> = OnceLock::new();
    let git = GIT.get_or_init(|| installed("git").unwrap_or_else(|| "git".into()));
    let mut command = Command::new(git);
    command
        .arg("-C")
        .arg(dir)
        .stdin(Stdio::null())
        .env("PATH", search_path())
        .envs(ENVIRONMENT);
    command
}

/// Starts `command` here with its streams piped, and has it serve the connection `input` and
/// `output` are ([`relayed`]) until it ends.
fn serve_here(
    command: &mut Command,
    input: impl Read + Send,
    output: impl Write + Send,
) -> std::result::Result<Served, String> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let forwarded = match (child.stdin.take(), child.stdout.take(), child.stderr.take()) {
        (Some(feed), Some(heard), Some(said)) => Ok(relayed((feed, heard, said), input, output)),
        _ => Err(GitError::refused(
            "Git started without the pipes it was given.",
        )),
    };
    let status = child.wait().map_err(|error| error.to_string())?;
    Ok((Status::Here(status), forwarded))
}

/// Relays a connection through a command's streams, `feed`, what it reads, `heard`, what it
/// prints, and `said`, what it says: `input` to `feed` and `heard` to `output`, each as it comes,
/// and `said` read whole. Ends once `heard` has, and `input` too: whether all it printed was
/// passed on, and what it said.
pub(crate) fn relayed(
    (feed, heard, mut said): (impl Write + Send, impl Read + Send, impl Read),
    input: impl Read + Send,
    output: impl Write + Send,
) -> (io::Result<()>, String) {
    std::thread::scope(|scope| {
        scope.spawn(move || relay(input, feed));
        let sending = scope.spawn(move || relay(heard, output));
        let mut told = String::new();
        said.read_to_string(&mut told).ok();
        let sent = sending
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        (sent, told)
    })
}

/// `path` as a container's API takes it: its bytes as text.
pub(crate) fn spelled(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn could_not_run(error: &str) -> GitError {
    GitError::refused(format!("Could not run git: {error}"))
}

/// Splits `-z` output into its NUL-terminated fields.
pub(crate) fn nul_fields(output: &str) -> impl Iterator<Item = &str> {
    output.strip_suffix('\0').unwrap_or(output).split('\0')
}

#[cfg(test)]
mod tests {
    use super::Git;

    thread_local! {
        /// How often this thread has forked the process.
        static FORKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    extern "C" fn forking() {
        FORKS.set(FORKS.get() + 1);
    }

    #[test]
    fn git_and_the_github_cli_are_started_without_forking_the_app() {
        // SAFETY: the handler only counts, on the thread that forks.
        unsafe { libc::pthread_atfork(Some(forking), None, None) };
        let here = std::env::current_dir().unwrap();
        Git::at(&koyo_place::Place::Here, &here)
            .arg("--version")
            .read()
            .unwrap();
        if let Ok(gh) = Git::github_cli(&here) {
            gh.arg("--version").read().unwrap();
        }
        assert_eq!(FORKS.get(), 0, "the app was forked to start git");
    }
}
