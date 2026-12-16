//! What Koyo runs without its window, shared by the app and a headless host (docs/remote.md
//! 7.1): the right to block ([`blocking`]) and the log ([`logs`]); the daemons of a data folder
//! and how each is started ([`daemons`]), from the path of this program that stays the same
//! across versions ([`install`]); a CLI chat's command ([`cli_chat`]); a program run in a
//! worktree's container ([`container`]); remote access's
//! ([`remote`]); a Linux host's install and update ([`install`], [`update`]) and the script that
//! enrols a host over SSH ([`enrol`]), with what fetches a release ([`fetch`]); and the
//! [`Command`]s the app's executable and the headless host's run the same way, where each
//! harness is among them ([`harnesses`]). Nothing here links GPUI.

pub mod agent_host;
pub mod blocking;
pub mod cli_chat;
pub mod container;
pub mod daemons;
pub mod enrol;
pub mod fetch;
pub mod harnesses;
pub mod install;
pub mod logs;
pub mod remote;
pub mod update;

use std::io::{self, Write as _};
use std::process::ExitCode;

use koyo_gateway::Ended;
use koyo_term_mcp::Daemons;

/// What updates a host when a member of its pool asks (`docs/remote.md` 7.6), which the program
/// that runs `koyo gateway` hands it: a Linux install's ([`update::LinuxUpdater`]) or the app's
/// on a Mac.
pub use koyo_gateway::{Report, Updater};

use crate::blocking::{Blocking, at_launch};
use crate::daemons::Daemon;

/// The commit this program was built from, the checkout's HEAD as its build script read it: with
/// the release, the build the gateway it runs says this device runs.
pub const COMMIT: &str = env!("KOYO_COMMIT");

/// A command of Koyo's program that runs with no window, the first word after the program's
/// name: the same in the app's executable and in the headless host's (`docs/remote.md` 7.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// `koyo termd`: the terminal daemon (`docs/terminals.md` 5).
    Termd,
    /// `koyo holder`: what keeps one terminal's program apart from the terminal daemon, which
    /// starts it (`koyo_termd::holder`).
    Holder,
    /// `koyo mcp`: the MCP server over stdio, for an agent: the terminals, and the app's tools
    /// where the install has the app.
    Mcp,
    /// `koyo cli-chat`: what a CLI chat's terminal runs, and its CLI runs to report
    /// (`docs/chat.md`).
    CliChat,
    /// `koyo container`: a program run in a worktree's container, its input, output and signals
    /// passed through (`docs/cloud.md` 3.3).
    Container,
    /// `koyo workspace`: the workspace service (`docs/remote.md` 7.2).
    Workspace,
    /// `koyo gateway`: the gateway (`docs/remote.md` 5).
    Gateway,
    /// `koyo harnesses`: where a harness is and its version, for the agent host that starts it
    /// (`docs/hosts.md` 5.2).
    Harnesses,
    /// `koyo remote`: remote access, on a host of its own (`docs/remote.md` 10.4).
    Remote,
    /// `koyo install`: puts the version it's run from in place, on Linux (`docs/remote.md` 7.5).
    #[cfg(target_os = "linux")]
    Install,
    /// `koyo update`: fetches, checks and switches to a version a client asks for, on Linux
    /// (`docs/remote.md` 7.6).
    #[cfg(target_os = "linux")]
    Update,
}

impl Command {
    const ALL: &[Command] = &[
        Command::Termd,
        Command::Holder,
        Command::Mcp,
        Command::CliChat,
        Command::Container,
        Command::Workspace,
        Command::Gateway,
        Command::Harnesses,
        Command::Remote,
        #[cfg(target_os = "linux")]
        Command::Install,
        #[cfg(target_os = "linux")]
        Command::Update,
    ];

    /// The command called `word`, if it's one.
    pub fn named(word: &str) -> Option<Command> {
        (Command::ALL.iter().copied()).find(|command| command.word() == word)
    }

    /// The word it's called by.
    pub fn word(self) -> &'static str {
        match self {
            Command::Termd => "termd",
            Command::Holder => koyo_termd::holder::WORD,
            Command::Mcp => "mcp",
            Command::CliChat => cli_chat::CLI_CHAT,
            Command::Container => container::CONTAINER,
            Command::Workspace => "workspace",
            Command::Gateway => "gateway",
            Command::Harnesses => harnesses::HARNESSES,
            Command::Remote => remote::REMOTE,
            #[cfg(target_os = "linux")]
            Command::Install => install::INSTALL,
            #[cfg(target_os = "linux")]
            Command::Update => update::UPDATE,
        }
    }

    /// Runs it with `args`, the words after its own, as Koyo's `release`, which the program
    /// that runs it knows, built from [`COMMIT`], in an install that has the app when `app`, whose
    /// gateway updates this host with `updater`, if it updates itself. Call it before anything else in the process
    /// sets a logger or starts a thread: a daemon sets its own.
    pub fn run(
        self,
        args: impl Iterator<Item = String>,
        release: &'static str,
        app: bool,
        updater: Option<Box<dyn Updater>>,
    ) -> ExitCode {
        match self {
            Command::Holder => koyo_termd::holder::main(args),
            Command::Termd => match install::program() {
                Ok(koyo) => koyo_termd::main(args, release, koyo),
                Err(error) => fail(self, &format!("can't find its own program: {error}")),
            },
            Command::Mcp => koyo_term_mcp::main(
                args,
                || at_launch("the terminal daemon's service", mcp_daemons),
                app,
                release,
            ),
            Command::CliChat => {
                at_launch("a CLI chat", |may| cli_chat::run::main(args, release, may))
            }
            Command::Container => {
                at_launch("a container's program", |may| container::main(args, may))
            }
            Command::Workspace => match install::program() {
                Ok(koyo) => {
                    let own = koyo_workspaced::Own {
                        program: koyo,
                        words: vec![self.word().to_owned()],
                    };
                    koyo_workspaced::main(release, own, args)
                }
                Err(error) => fail(self, &format!("can't find its own program: {error}")),
            },
            Command::Gateway => match koyo_gateway::main(release, COMMIT, updater, args) {
                Ended::Removed(dir) => {
                    match at_launch("the removed gateway's job", |may| {
                        remote::removed(&dir, may)
                    }) {
                        Ok(()) => ExitCode::SUCCESS,
                        Err(error) => fail(self, &format!("can't take its job away: {error}")),
                    }
                }
                ended => ended.code(),
            },
            Command::Harnesses => at_launch("a harness's lookup", |may| harnesses::main(args, may)),
            Command::Remote => at_launch("remote access", |may| remote::main(args, release, may)),
            #[cfg(target_os = "linux")]
            Command::Install => at_launch("the install", |may| install::main(args, release, may)),
            #[cfg(target_os = "linux")]
            Command::Update => at_launch("the update", |may| update::main(args, release, may)),
        }
    }
}

/// What a program that runs these commands, and nothing else, says when it's given none of
/// them.
pub fn usage() -> String {
    let words: Vec<&str> = Command::ALL.iter().copied().map(Command::word).collect();
    format!("usage: koyo <{}> [ARGS]", words.join(" | "))
}

/// How `koyo mcp` reaches the terminal daemon of the data folder it's run on: through the
/// service manager that keeps it running, or by starting it when none runs.
fn mcp_daemons(may: Blocking<'_>) -> io::Result<Daemons> {
    let data = koyo_daemon::data_dir().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "there's no data folder to find the terminal daemon in",
        )
    })?;
    let terminal = Daemon::terminal(&data)?;
    Ok(if terminal.kept(may)? {
        Daemons::Kept
    } else {
        Daemons::Started(terminal.command())
    })
}

fn fail(command: Command, message: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "koyo {}: {message}", command.word());
    ExitCode::FAILURE
}
