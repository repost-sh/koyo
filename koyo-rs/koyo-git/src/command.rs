//! Running `git`: one process per command, in a fixed environment, its output read as text.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime};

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

/// A git command run in `dir`.
pub(crate) struct Git {
    command: Command,
    dir: PathBuf,
    line: String,
}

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

/// The program `name` where it's first found on the [`search_path`]. A program is run by its
/// path, not looked up by its name as it starts: with a `PATH` of its own to look in, the
/// standard library starts a named one by forking the app, whose child runs the app's own
/// `atfork` handlers before it becomes the program. The app holds the browser engine, and a
/// fork taken while one of the engine's threads held a lock left that child waiting on it for
/// good, the thread that asked for git with it (`docs/native-pages.md` 11). By its path it's
/// spawned, with no copy of the app in between.
fn installed(name: &str) -> Option<PathBuf> {
    std::env::split_paths(search_path())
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
    /// The GitHub CLI in place of git, run in `dir`, where it's installed.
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
            command,
            dir: dir.to_owned(),
            line: "gh".into(),
        })
    }

    pub fn new(dir: &Path) -> Self {
        static GIT: OnceLock<PathBuf> = OnceLock::new();
        let git = GIT.get_or_init(|| installed("git").unwrap_or_else(|| "git".into()));
        let mut command = Command::new(git);
        command
            .arg("-C")
            .arg(dir)
            .stdin(Stdio::null())
            .env("PATH", search_path())
            .env("LC_ALL", "C")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0");
        Git {
            command,
            dir: dir.to_owned(),
            line: "git".into(),
        }
    }

    /// Sets `key` to `value` in the command's environment.
    pub(crate) fn env(mut self, key: &str, value: impl AsRef<OsStr>) -> Self {
        self.command.env(key, value);
        self
    }

    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        let arg = arg.as_ref();
        self.line.push(' ');
        self.line.push_str(&arg.to_string_lossy());
        self.command.arg(arg);
        self
    }

    pub fn args<I: IntoIterator<Item = A>, A: AsRef<OsStr>>(self, args: I) -> Self {
        args.into_iter().fold(self, Git::arg)
    }

    /// Runs the command and returns what it printed.
    pub fn read(mut self) -> Result<String> {
        let output = self.output()?;
        self.answer(&output)
    }

    /// Runs a query that exits with 1 when it finds nothing, like `config --get-regexp` or
    /// `rev-parse --verify --quiet`: what it printed, or `None` when it found nothing.
    pub(crate) fn find(mut self) -> Result<Option<String>> {
        let output = self.output()?;
        if output.status.code() == Some(1) {
            return Ok(None);
        }
        self.answer(&output).map(Some)
    }

    /// Runs the command as one end of a connection: it reads what comes from `input` and what it
    /// prints goes to `output` as it comes, until it has ended and `input` has too.
    pub(crate) fn serve(
        mut self,
        mut input: impl Read + Send,
        mut output: impl Write + Send,
    ) -> Result<()> {
        self.command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let started = Instant::now();
        let mut child = self.command.spawn().map_err(|error| {
            self.ran(Err(&error), started);
            could_not_run(&error)
        })?;
        let forwarded = match (child.stdin.take(), child.stdout.take(), child.stderr.take()) {
            (Some(mut feed), Some(mut heard), Some(mut said)) => Ok(std::thread::scope(|scope| {
                scope.spawn(move || std::io::copy(&mut input, &mut feed));
                let sending = scope.spawn(move || {
                    std::io::copy(&mut heard, &mut output).and_then(|_| output.flush())
                });
                let mut told = String::new();
                said.read_to_string(&mut told).ok();
                let sent = sending
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                (sent, told)
            })),
            _ => Err(GitError::refused(
                "Git started without the pipes it was given.",
            )),
        };
        let status = child.wait();
        self.ran(status.as_ref().copied(), started);
        let status = status.map_err(|error| could_not_run(&error))?;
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
        self.command.stdout(Stdio::null()).stderr(Stdio::null());
        let started = Instant::now();
        let status = self.command.status();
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
    fn output(&mut self) -> Result<Output> {
        let started = Instant::now();
        let output = self.command.output();
        self.ran(output.as_ref().map(|output| output.status), started);
        output.map_err(|error| could_not_run(&error))
    }

    /// What the command printed, when `output` says it succeeded; else its error.
    fn answer(&self, output: &Output) -> Result<String> {
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        Err(self.failed(output.status, &String::from_utf8_lossy(&output.stderr)))
    }

    /// Notes in the log how the command, `started` then, ended, or that it couldn't start.
    fn ran(&self, ended: std::result::Result<ExitStatus, &std::io::Error>, started: Instant) {
        let (line, dir, took) = (&self.line, self.dir.display(), started.elapsed());
        match ended {
            Ok(status) => log::debug!("`{line}` in {dir}: {status} after {took:.1?}"),
            Err(error) => log::debug!("`{line}` in {dir} couldn't start: {error}"),
        }
    }

    /// The error of the command, which ended with `status` after saying `stderr`: git's own
    /// words, less its hints and its `fatal:` and `error:`, or that it failed when it said none.
    fn failed(&self, status: ExitStatus, stderr: &str) -> GitError {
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

fn could_not_run(error: &std::io::Error) -> GitError {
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
        Git::new(&here).arg("--version").read().unwrap();
        if let Ok(gh) = Git::github_cli(&here) {
            gh.arg("--version").read().unwrap();
        }
        assert_eq!(FORKS.get(), 0, "the app was forked to start git");
    }
}
