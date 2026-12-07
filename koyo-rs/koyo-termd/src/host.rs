//! What the daemon knows of the machine it runs on, from which it names and builds the
//! terminals it's asked for (`docs/remote.md` 6.5): a client says what it wants, and the host
//! builds it from what is its own, its shell, its `koyo` and its data folder, never from a path
//! of the client's machine.
//!
//! What a terminal's program starts from: the login shell's environment, as
//! `$SHELL -l -c 'env -0'` prints it (`docs/remote.md` 6.5), read once, at the first
//! terminal's start. A daemon a service manager starts has a bare `PATH`, and an app started
//! from the Dock has little more; the login shell has the person's. A login shell, not an
//! interactive one, whose rc files would print, prompt or hang: as the agent host reads it
//! (`koyo-agent-host/src/providers/shared/environment.ts`).

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::io::{self, Read as _};
use std::os::unix::ffi::OsStringExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use koyo_term_control::terminal::name_after;
use koyo_term_control::{CliChat, Program};
use parking_lot::Mutex;

use crate::session::integration::BashVersion;

/// How long `bash --version` may take.
const VERSION_LIMIT: Duration = Duration::from_secs(5);
/// How long the login shell may take to print its environment.
const LOGIN_LIMIT: Duration = Duration::from_secs(5);
/// The most a program asked here may print before it's taken as broken.
const OUTPUT_LIMIT: u64 = 4 << 20;

pub struct Host {
    /// The release of Koyo the daemon came with, which every client is told.
    pub release: &'static str,
    /// The `koyo` the daemon was started as, which runs a chat's CLI.
    pub koyo: PathBuf,
    /// The data folder the daemon's own is in, which that `koyo` runs a chat on.
    pub data_dir: PathBuf,
    /// The user's shell, which a terminal runs when it's asked for no program.
    pub shell: PathBuf,
    /// The login shell's environment, once it's read at the first terminal's start, or why it
    /// couldn't be.
    login: OnceLock<Result<Vec<(OsString, OsString)>, String>>,
    /// The version of each bash a terminal ran, asked once per path.
    bash: Mutex<HashMap<PathBuf, Option<BashVersion>>>,
}

impl Host {
    pub fn new(release: &'static str, koyo: PathBuf, data_dir: PathBuf, shell: PathBuf) -> Host {
        Host {
            release,
            koyo,
            data_dir,
            shell,
            login: OnceLock::new(),
            bash: Mutex::default(),
        }
    }

    /// What a terminal named after the shell is called: `zsh`, `bash`, `fish`.
    pub fn shell_name(&self) -> String {
        let file = (self.shell.file_name()).map(|name| name.to_string_lossy().into_owned());
        file.as_deref()
            .and_then(name_after)
            .unwrap_or_else(|| "shell".to_owned())
    }

    /// The argv that runs `program` here, empty for the login shell, and the chat it runs.
    pub fn command(&self, program: Program) -> (Vec<String>, Option<CliChat>) {
        match program {
            Program::Shell => (Vec::new(), None),
            Program::Line(line) => {
                let shell = self.shell.to_string_lossy().into_owned();
                (vec![shell, "-lc".to_owned(), line], None)
            }
            Program::Argv { program, args } => {
                let mut argv = vec![program];
                argv.extend(args);
                (argv, None)
            }
            Program::Chat(chat) => (chat.command(&self.koyo, &self.data_dir), Some(chat)),
        }
    }

    /// What a terminal's program starts from: the login environment of the shell, read now the
    /// first time, or, when it couldn't be read, which is logged, the daemon's own.
    pub fn base_environment(&self) -> Vec<(OsString, OsString)> {
        let read = self.login.get_or_init(|| {
            read(&self.shell).inspect_err(|error| {
                log::warn!(
                    "the login shell's environment couldn't be read ({error}); terminals get the daemon's own"
                );
            })
        });
        match read {
            Ok(environment) => environment.clone(),
            Err(_) => std::env::vars_os().collect(),
        }
    }

    /// Why the login environment couldn't be read, once it was tried and couldn't.
    pub fn environment_error(&self) -> Option<String> {
        self.login.get()?.as_ref().err().cloned()
    }

    /// The version of the bash at `path`, asked of it the first time; `None` when it couldn't
    /// say, which is logged.
    pub fn bash_version(&self, path: &Path) -> Option<BashVersion> {
        if let Some(known) = self.bash.lock().get(path) {
            return *known;
        }
        let mut command = Command::new(path);
        command.arg("--version");
        let printed = output(command, VERSION_LIMIT);
        let version = match &printed {
            Ok(printed) => BashVersion::parse(&String::from_utf8_lossy(printed)),
            Err(error) => {
                log::warn!("couldn't ask {} its version: {error}", path.display());
                None
            }
        };
        self.bash.lock().insert(path.to_owned(), version);
        version
    }
}

/// The first of `base`, then `base-2`, `base-3` and on, that `taken` doesn't have.
pub fn free_name(base: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(base) {
        return base.to_owned();
    }
    (2..=taken.len() + 1)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_else(|| base.to_owned())
}

/// The environment `shell` has as a login shell; an error says why it couldn't be read.
fn read(shell: &Path) -> Result<Vec<(OsString, OsString)>, String> {
    let mut command = Command::new(shell);
    command.args(["-l", "-c", "env -0"]);
    let printed = output(command, LOGIN_LIMIT)
        .map_err(|error| format!("{} -l -c 'env -0': {error}", shell.display()))?;
    let environment = parse(&printed);
    if !environment.iter().any(|(name, _)| name == "PATH") {
        return Err(format!(
            "{}'s login environment has no PATH",
            shell.display()
        ));
    }
    Ok(environment)
}

/// The variables `env -0` printed: each `NAME=value`, ended by a NUL.
fn parse(printed: &[u8]) -> Vec<(OsString, OsString)> {
    (printed.split(|&byte| byte == 0))
        .filter_map(|entry| {
            let equals = entry.iter().position(|&byte| byte == b'=')?;
            (equals > 0).then(|| {
                (
                    OsString::from_vec(entry[..equals].to_vec()),
                    OsString::from_vec(entry[equals + 1..].to_vec()),
                )
            })
        })
        .collect()
}

/// What `command` prints on its output, given no input, within `limit`; it runs in a group of
/// its own, which is killed if it takes longer or prints more than [`OUTPUT_LIMIT`], and fails
/// if it ends with an error.
fn output(mut command: Command, limit: Duration) -> io::Result<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    let pid = child.id();
    let Some(mut stdout) = child.stdout.take() else {
        return Err(io::Error::other("the program's output wasn't piped"));
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::Builder::new()
        .name("termd-output".into())
        .spawn(move || {
            let mut printed = Vec::new();
            let read = (&mut stdout)
                .take(OUTPUT_LIMIT + 1)
                .read_to_end(&mut printed);
            let _ = tx.send(read.map(|_| printed));
        })?;
    let Ok(printed) = rx.recv_timeout(limit) else {
        kill_group(pid);
        let _ = child.wait();
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("it took more than {}s", limit.as_secs()),
        ));
    };
    let printed = match printed {
        Ok(printed) if printed.len() as u64 <= OUTPUT_LIMIT => printed,
        unread => {
            kill_group(pid);
            let _ = child.wait();
            unread?;
            return Err(io::Error::other(format!(
                "it printed more than {OUTPUT_LIMIT} bytes"
            )));
        }
    };
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("it ended with {status}")));
    }
    Ok(printed)
}

fn kill_group(pid: u32) {
    // SAFETY: `killpg` takes two integers and touches no memory.
    unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn host(shell: impl Into<PathBuf>) -> Host {
        Host::new(
            "1.0.0",
            "/Apps/Koyo/koyo".into(),
            "/data".into(),
            shell.into(),
        )
    }

    /// A shell for a test, at `name` under the target folder, that runs `script` whatever
    /// it's asked. A process of its own writes it beside its place and moves it there whole.
    /// Written here, it would be open for writing in whatever another test's thread starts
    /// meanwhile, until that program runs, and Linux runs no file open for writing anywhere
    /// ("Text file busy"); and a test running the one another test writes again runs either,
    /// never one cut short.
    pub(crate) fn stub_shell(name: &str, script: &str) -> PathBuf {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-shells");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let writes =
            r#"printf '#!/bin/sh\n%s\n' "$1" > "$2.$$" && chmod 755 "$2.$$" && mv "$2.$$" "$2""#;
        let written = Command::new("/bin/sh")
            .args(["-c", writes, "sh", script])
            .arg(&path)
            .status()
            .unwrap();
        assert!(written.success(), "{} wasn't written", path.display());
        path
    }

    #[test]
    fn names_count_up_past_the_taken_ones() {
        let taken = |names: &[&str]| -> BTreeSet<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert_eq!(free_name("zsh", &taken(&[])), "zsh");
        assert_eq!(free_name("zsh", &taken(&["zsh"])), "zsh-2");
        assert_eq!(
            free_name("zsh", &taken(&["zsh", "zsh-2", "zsh-3"])),
            "zsh-4"
        );
        assert_eq!(free_name("zsh", &taken(&["zsh-2"])), "zsh");
    }

    #[test]
    fn the_host_builds_each_program_from_what_is_its_own() {
        let host = host("/usr/bin/bash");
        assert_eq!(host.shell_name(), "bash");
        assert_eq!(host.command(Program::Shell), (Vec::new(), None));
        assert_eq!(
            host.command(Program::Line("pnpm dev".into())).0,
            ["/usr/bin/bash", "-lc", "pnpm dev"]
        );
        let argv = Program::Argv {
            program: "make".into(),
            args: vec!["test".into()],
        };
        assert_eq!(host.command(argv).0, ["make", "test"]);
        let chat = CliChat {
            provider: "claude".into(),
            id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
        };
        let (command, of) = host.command(Program::Chat(chat.clone()));
        assert_eq!(
            command,
            [
                "/Apps/Koyo/koyo",
                "cli-chat",
                "run",
                "claude",
                "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11",
                "--data-dir",
                "/data"
            ]
        );
        assert_eq!(of, Some(chat));
    }

    #[test]
    fn env_dash_zero_reads_as_its_variables() {
        let parsed = parse(b"PATH=/a:/b\0EMPTY=\0MULTI=one\ntwo\0=nameless\0junk\0");
        let parsed: Vec<(String, String)> = (parsed.into_iter())
            .map(|(name, value)| (name.into_string().unwrap(), value.into_string().unwrap()))
            .collect();
        assert_eq!(
            parsed,
            [
                ("PATH".to_owned(), "/a:/b".to_owned()),
                ("EMPTY".to_owned(), String::new()),
                ("MULTI".to_owned(), "one\ntwo".to_owned()),
            ]
        );
    }

    #[test]
    fn a_login_environment_without_a_path_or_in_time_is_an_error() {
        let pathless = stub_shell("pathless", "printf 'HOME=/h\\0'");
        let error = read(&pathless).unwrap_err();
        assert!(error.contains("no PATH"), "{error}");
        let failing = stub_shell("failing", "exit 3");
        assert!(read(&failing).is_err());
        let mut slow = Command::new("/bin/sh");
        slow.args(["-c", "sleep 30"]);
        let error = output(slow, Duration::from_millis(200)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn a_failure_is_kept_and_leaves_the_daemons_own() {
        let host = host(stub_shell("broken", "exit 1"));
        assert_eq!(host.environment_error(), None, "not read yet");
        let base = host.base_environment();
        assert!(host.environment_error().is_some());
        assert_eq!(base.len(), std::env::vars_os().count());
    }
}
