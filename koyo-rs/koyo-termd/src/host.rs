//! What the daemon knows of the machine it runs on, from which it builds the terminals it's
//! asked for: a client says what it wants, and the host
//! builds it from what is its own, its shell, its `koyo` and its data folder, never from a path
//! of the client's machine.
//!
//! What a terminal's program starts from: the login shell's environment, as
//! `koyo_daemon::login` reads it, once, at the first terminal's start.
//!
//! Where a terminal runs, here or in a worktree's container on a server, its `places` say of its
//! worktree's folder, or of its own folder for a terminal of none: a
//! container's terminal runs the base's bash, never the host's shell, in the login shell `koyo
//! container exec` starts it in, and a chat's CLI is told its folder, which may be a
//! container's.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use koyo_daemon::login;
use koyo_gateway_control::GatewayDir;
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::start::StartEnvironment;
use koyo_place::{Place, Places};
use koyo_term_control::{CliChat, Program, TerminalRecord, WorktreeRef};
use parking_lot::Mutex;

use crate::session::integration::BashVersion;
use crate::worktree;

/// How long `bash --version` may take.
const VERSION_LIMIT: Duration = Duration::from_secs(5);

/// The shell of every worktree's container, the base's bash.
const CONTAINED_SHELL: &str = "/bin/bash";

pub struct Host {
    /// The release of Koyo the daemon came with, which every client is told.
    pub release: &'static str,
    /// The `koyo` the daemon was started as, which runs a chat's CLI.
    pub koyo: PathBuf,
    /// The data folder the daemon's own is in, which that `koyo` runs a chat on.
    pub data_dir: PathBuf,
    /// The daemon's own folder, Koyo's user's alone, where it writes the environment of a
    /// program in a container for `koyo container exec` to take.
    pub dir: PathBuf,
    /// The user's shell, which a terminal here runs when it's asked for no program.
    pub shell: PathBuf,
    /// Where each folder is: here, or in a worktree's container.
    pub places: Places,
    /// The login shell's environment, once it's read at the first terminal's start; none when
    /// it couldn't be, which is logged.
    login: OnceLock<Option<Vec<(OsString, OsString)>>>,
    /// The version of each bash a terminal ran, asked once per path.
    bash: Mutex<HashMap<PathBuf, Option<BashVersion>>>,
}

/// What a terminal runs, as the host builds it from the program it's asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    /// Its program and arguments, none for the login shell.
    pub command: Vec<String>,
    /// The chat it runs, when it runs one.
    pub chat: Option<CliChat>,
    /// The process of its worktree's `.koyo/koyo.yml` it runs, when it runs one.
    pub process: Option<String>,
    /// What it runs, as a person reads it (`TerminalRecord::runs`).
    pub runs: String,
    /// The line typed into its login shell once it's at its prompt, when one is.
    pub typed: Option<String>,
}

impl Built {
    /// `record`, running this from now on.
    pub fn onto(self, record: TerminalRecord) -> TerminalRecord {
        TerminalRecord {
            command: self.command,
            chat: self.chat,
            process: self.process,
            runs: self.runs,
            ..record
        }
    }
}

/// The folder whose place a terminal of `worktree` opened in `cwd` runs in, at every launch:
/// its worktree's, or for one of no worktree `cwd`, as it's opened, before its program says
/// anything of its folder.
pub fn runs_in(worktree: Option<&WorktreeRef>, cwd: &Path) -> PathBuf {
    worktree.map_or_else(|| cwd.to_path_buf(), |worktree| worktree.path.clone())
}

impl Host {
    pub fn new(
        release: &'static str,
        koyo: PathBuf,
        (data_dir, dir): (PathBuf, PathBuf),
        shell: PathBuf,
        places: Places,
    ) -> Host {
        Host {
            release,
            koyo,
            data_dir,
            dir,
            shell,
            places,
            login: OnceLock::new(),
            bash: Mutex::default(),
        }
    }

    /// Where a terminal that runs in the place of `runs_in` ([`runs_in`]) and whose folder is
    /// `cwd` runs, and the folder it starts in: in that place at every launch, wherever its
    /// program said its folder moved to. It starts in its folder where that is in its place, in a
    /// container plainly in the container's worktree, by which `koyo container exec` names the
    /// container; else in `runs_in`.
    pub fn place(&self, runs_in: &Path, cwd: &Path) -> (Place, PathBuf) {
        let place = self.places.of(runs_in);
        let stays = match &place {
            Place::Here => matches!(self.places.of(cwd), Place::Here),
            Place::Container(container) => worktree::inside(cwd, &container.worktree()),
        };
        let start = if stays { cwd } else { runs_in };
        (place, start.to_path_buf())
    }

    /// The shell a terminal at `place` runs when it's asked for no program: the user's here, as
    /// a login shell, the base's bash in a worktree's container, interactive in the login shell
    /// its helper starts.
    pub fn shell(&self, place: &Place) -> PathBuf {
        match place {
            Place::Here => self.shell.clone(),
            Place::Container(_) => PathBuf::from(CONTAINED_SHELL),
        }
    }

    /// What a person reads of the shell a terminal at `place` runs: its file's name, `zsh`,
    /// `bash`, `fish`.
    pub fn shell_name(&self, place: &Place) -> String {
        let shell = self.shell(place);
        (shell.file_name().unwrap_or(shell.as_os_str()))
            .to_string_lossy()
            .into_owned()
    }

    /// What runs `program` at `place` in `cwd`: its argv, empty for the login shell, told where
    /// the daemon's containers are for a chat, which may start the chat's CLI in one, and what
    /// it runs as a person reads it. A line, and a process's, runs in the user's login shell
    /// here, and in the base's bash in a container, whose helper starts it in a login shell
    /// already.
    pub fn build(&self, program: Program, place: &Place, cwd: &Path) -> Built {
        let runs = program.runs(&self.shell_name(place));
        let line = |line: String| self.line_command(place, line);
        let mut typed = None;
        let (command, chat, process) = match program {
            Program::Shell => (Vec::new(), None, None),
            Program::Typed(said) => {
                typed = Some(said);
                (Vec::new(), None, None)
            }
            Program::Line(said) => (line(said), None, None),
            Program::Argv { program, args } => {
                let mut argv = vec![program];
                argv.extend(args);
                (argv, None, None)
            }
            Program::Chat(chat) => {
                let mut command = chat.command(&self.koyo, &self.data_dir, cwd);
                command.extend(self.places.site().words());
                (command, Some(chat), None)
            }
            Program::Process {
                process,
                line: said,
            } => (line(said), None, Some(process)),
        };
        Built {
            command,
            chat,
            process,
            runs,
            typed,
        }
    }

    /// What runs the command line `line` at `place`: the user's login shell here, the base's
    /// bash in a container, whose helper starts it in a login shell already.
    fn line_command(&self, place: &Place, line: String) -> Vec<String> {
        let (shell, flags) = match place {
            Place::Here => (self.shell.to_string_lossy().into_owned(), "-lc"),
            Place::Container(_) => (CONTAINED_SHELL.to_owned(), "-c"),
        };
        vec![shell, flags.to_owned(), line]
    }

    /// What `record` runs, as the program that runs it again: its chat; the login shell for no
    /// command; the line of a command this host runs lines with at its place, its process's when
    /// it runs one; else its program and arguments.
    pub fn program_of(&self, record: &TerminalRecord) -> Program {
        if let Some(chat) = &record.chat {
            return Program::Chat(chat.clone());
        }
        let lines_with = self.line_command(&self.places.of(&record.runs_in), String::new());
        let line = match record.command.as_slice() {
            [shell, flags, line] if lines_with[..2] == [shell.clone(), flags.clone()] => {
                Some(line.clone())
            }
            _ => None,
        };
        match (record.process.clone(), line) {
            (Some(process), Some(line)) => Program::Process { process, line },
            (None, Some(line)) => Program::Line(line),
            (_, None) => Program::argv(record.command.clone()),
        }
    }

    /// What `record` runs, as a person reads it ([`Program::runs`] of [`Host::program_of`]).
    pub fn ran(&self, record: &TerminalRecord) -> String {
        let shell = self.shell_name(&self.places.of(&record.runs_in));
        self.program_of(record).runs(&shell)
    }

    /// What a terminal's program starts from: the login environment of the shell, read now the
    /// first time, or, when it couldn't be read, which is logged, the daemon's own.
    pub fn base_environment(&self) -> Vec<(OsString, OsString)> {
        let read = self.login.get_or_init(|| {
            let read = login::environment(&self.shell).inspect_err(|error| {
                log::warn!(
                    "the login shell's environment couldn't be read ({error}); terminals get the daemon's own"
                );
            });
            read.ok()
        });
        match read {
            Some(environment) => environment.clone(),
            None => std::env::vars_os().collect(),
        }
    }

    /// What a program started now is given of the pool's account in use, as the gateway of this
    /// data folder decided it (`koyo_gateway_control::start`): read at each start and never
    /// kept, so a terminal started after a switch has what's given now and one started before
    /// keeps what it had. Nothing with no file, or one that can't be read, which is logged.
    pub fn start_environment(&self) -> StartEnvironment {
        let gateway = GatewayDir::in_data(&self.data_dir);
        StartEnvironment::read(&gateway).unwrap_or_else(|error| {
            log::warn!("what the gateway gives a program started now can't be read: {error}");
            StartEnvironment::default()
        })
    }

    /// What this machine is as a host (`koyo_gateway_control::as_host`): the main machine it
    /// follows, and what a program started now is given of Koyo's copies. Read at each start, as
    /// the account's file is; it stays while the device follows its main machine, the gateway
    /// stopped or not. None on any other device, or from a file that can't be read, which is
    /// logged.
    pub fn as_host(&self) -> Option<AsHost> {
        let gateway = GatewayDir::in_data(&self.data_dir);
        AsHost::read(&gateway).unwrap_or_else(|error| {
            log::warn!("what this machine is as a host can't be read: {error}");
            None
        })
    }

    /// The version of the bash at `path`, asked of it the first time; `None` when it couldn't
    /// say, which is logged.
    pub fn bash_version(&self, path: &Path) -> Option<BashVersion> {
        if let Some(known) = self.bash.lock().get(path) {
            return *known;
        }
        let mut command = Command::new(path);
        command.arg("--version");
        let printed = login::output(command, VERSION_LIMIT);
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use koyo_place::{Client, Layout};

    /// A host whose worktrees' containers are in `/work`, which only the tests name.
    pub(crate) fn host(shell: impl Into<PathBuf>) -> Host {
        let layout = Layout {
            work: "/work".to_owned(),
            home: "/home/koyo".to_owned(),
        };
        let places = Places::new(Client::new("/work/incus.sock", koyo_place::PROJECT), layout);
        let folders = ("/data".into(), "/data/term".into());
        Host::new("1.0.0", "/Apps/Koyo/koyo".into(), folders, shell.into(), places)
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

    /// A worktree's container's shell is the base's bash, whatever the server's own is, and a
    /// chat's CLI is told where the daemon's containers are; what each runs reads as a person
    /// asked for it, the login shell as its name where it runs.
    #[test]
    fn the_host_builds_each_program_from_what_is_its_own() {
        let host = host("/usr/bin/zsh");
        let (here, contained) = (Path::new("/src/app"), Path::new("/work/web/src"));
        let (at_here, at_contained) = (host.places.of(here), host.places.of(contained));
        let shell = host.build(Program::Shell, &at_here, here);
        assert_eq!((shell.command.len(), shell.runs.as_str()), (0, "zsh"));
        assert_eq!(
            host.build(Program::Shell, &at_contained, contained).runs,
            "bash"
        );
        let line = || Program::Line("pnpm dev".into());
        let built = host.build(line(), &at_here, here);
        assert_eq!(built.command, ["/usr/bin/zsh", "-lc", "pnpm dev"]);
        assert_eq!(built.runs, "pnpm dev");
        assert_eq!(
            host.build(line(), &at_contained, contained).command,
            ["/bin/bash", "-c", "pnpm dev"]
        );
        let process = Program::Process {
            process: "web".into(),
            line: "pnpm dev".into(),
        };
        let built = host.build(process, &at_here, here);
        assert_eq!(built.command, ["/usr/bin/zsh", "-lc", "pnpm dev"]);
        assert_eq!((built.process.as_deref(), built.runs.as_str()), (Some("web"), "pnpm dev"));
        let argv = Program::Argv {
            program: "make".into(),
            args: vec!["test".into()],
        };
        let built = host.build(argv, &at_here, here);
        assert_eq!((built.command.join(" "), built.runs), ("make test".into(), "make test".into()));
        let chat = CliChat {
            provider: "claude".into(),
            id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
        };
        let built = host.build(Program::Chat(chat.clone()), &at_contained, contained);
        assert_eq!(built.runs, "claude");
        assert_eq!(
            built.command,
            [
                "/Apps/Koyo/koyo",
                "cli-chat",
                "run",
                "claude",
                "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11",
                "--data-dir",
                "/data",
                "--cwd",
                "/work/web/src",
                "--incus",
                "/work/incus.sock",
                "--work",
                "/work",
                "--home",
                "/home/koyo"
            ]
        );
        assert_eq!(built.chat, Some(chat));
    }

    #[test]
    fn a_failure_leaves_the_daemons_own() {
        let host = host(stub_shell("broken", "exit 1"));
        let base = host.base_environment();
        assert_eq!(base.len(), std::env::vars_os().count());
    }
}
