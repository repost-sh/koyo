//! `koyo container exec` (`docs/cloud.md` 3.3 and 5): runs a program in the worktree container
//! its folder names (C11), as the agent host runs a chat's harness there and a CLI chat its CLI.
//! Its input, output and signals pass through, and with `--terminal` the program has a terminal
//! of its own, the size of this one, which follows this one's ([`relay`], [`signals`]). The
//! program's environment is this command's own, whole, which the place gives it through a file
//! in the container, never Incus's request nor a command line (claim 13). It exits as the
//! program did ([`exec`]).

pub mod exec;
mod relay;
pub mod signals;

use std::ffi::OsString;
use std::process::ExitCode;

use koyo_place::{Places, Shell, container_exec};

use crate::blocking::Blocking;
use signals::Held;

/// The command that runs a program in a container, and its words, which a terminal of a
/// container's folder runs its program with (`container_exec::command`).
pub const CONTAINER: &str = container_exec::SUBCOMMAND;
const EXEC: &str = container_exec::EXEC;
const TERMINAL: &str = container_exec::TERMINAL;
const PLAIN: &str = container_exec::PLAIN;
const CWD: &str = container_exec::CWD;
const END: &str = container_exec::END;

/// What `koyo container exec` is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// Whether the program has a terminal of its own, the size of this one, whose keys it reads.
    pub terminal: bool,
    /// What it starts in: a login shell, which loads the project's environment, unless
    /// `--plain`.
    pub shell: Shell,
    /// Its folder in the container, which names the container.
    pub cwd: String,
    /// The program and its arguments.
    pub argv: Vec<String>,
}

/// Runs `koyo container`, given the words after it, on this server's Incus, with this
/// process's environment. The signals it passes on are held first, before anything starts a
/// thread.
pub fn main(args: impl Iterator<Item = String>, may: Blocking<'_>) -> ExitCode {
    let held = signals::hold();
    run(args, &Places::server(), std::env::vars_os(), &held, may)
}

/// Runs `koyo container`, given the words after it, on the containers of `places`, the
/// program's environment `environment`, with the signals `held` held on this thread since
/// before any thread started; and says how it ended, as the command exits.
pub fn run(
    args: impl IntoIterator<Item = String>,
    places: &Places,
    environment: impl IntoIterator<Item = (OsString, OsString)>,
    held: &Held,
    may: Blocking<'_>,
) -> ExitCode {
    match parse(args) {
        Ok(asked) => exec::run(places, &asked, environment, held, may),
        Err(usage) => exec::failed(&usage),
    }
}

/// Reads the words after `container`; an error is the usage.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Asked, String> {
    let usage = || {
        format!(
            "usage: koyo {CONTAINER} {EXEC} [{TERMINAL}] [{PLAIN}] {CWD} <folder> {END} \
             <program> [<arg>...]"
        )
    };
    let mut args = args.into_iter();
    if args.next().as_deref() != Some(EXEC) {
        return Err(usage());
    }
    let (mut terminal, mut shell, mut cwd) = (false, Shell::Login, None);
    loop {
        match args.next().as_deref() {
            Some(TERMINAL) => terminal = true,
            Some(PLAIN) => shell = Shell::Plain,
            Some(CWD) if cwd.is_none() => cwd = Some(args.next().ok_or_else(usage)?),
            Some(END) => break,
            _ => return Err(usage()),
        }
    }
    let program: Vec<String> = args.collect();
    match cwd {
        Some(cwd) if !program.is_empty() => Ok(Asked {
            terminal,
            shell,
            cwd,
            argv: program,
        }),
        _ => Err(usage()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn an_exec_names_its_folder_and_its_program_and_may_ask_for_a_terminal_or_no_shell() {
        let folder = "/var/lib/koyo/work/web";
        let asked = parse(words(&["exec", "--cwd", folder, "--", "claude", "--", "-p"]));
        let expected = Asked {
            terminal: false,
            shell: Shell::Login,
            cwd: folder.to_owned(),
            argv: words(&["claude", "--", "-p"]),
        };
        assert_eq!(asked, Ok(expected.clone()));
        let asked = parse(words(&[
            "exec", "--plain", "--cwd", folder, "--terminal", "--", "claude", "--", "-p",
        ]));
        let expected = Asked {
            terminal: true,
            shell: Shell::Plain,
            ..expected
        };
        assert_eq!(asked, Ok(expected));
    }

    #[test]
    fn the_command_a_containers_terminal_runs_is_read_as_it_was_built() {
        let folder = "/var/lib/koyo/work/web";
        let program = words(&["bash", "--", "-l"]);
        let koyo = Path::new("/k/koyo");
        let command = container_exec::command(koyo, Path::new(folder), true, program.clone());
        let expected = Asked {
            terminal: true,
            shell: Shell::Login,
            cwd: folder.to_owned(),
            argv: program,
        };
        assert_eq!(command[1], CONTAINER);
        assert_eq!(parse(command.into_iter().skip(2)), Ok(expected));
    }

    #[test]
    fn anything_else_is_answered_with_the_usage() {
        for asked in [
            &[][..],
            &["exec"],
            &["exec", "--cwd", "/w/web", "--"],
            &["exec", "--cwd", "/w/web", "sh"],
            &["exec", "--", "sh"],
            &["exec", "--cwd"],
            &["exec", "--cwd", "/w/a", "--cwd", "/w/b", "--", "sh"],
            &["exec", "--login", "--cwd", "/w/web", "--", "sh"],
            &["run", "--cwd", "/w/web", "--", "sh"],
        ] {
            let usage = parse(words(asked)).unwrap_err();
            assert!(usage.starts_with("usage: koyo container exec"), "{asked:?}");
        }
    }
}
