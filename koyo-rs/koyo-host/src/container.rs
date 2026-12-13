//! `koyo container exec` (`docs/cloud.md` 3.3 and 5): runs a program in the worktree container
//! its folder names (C11), as the agent host runs a chat's harness there and a CLI chat its CLI.
//! Its input, output and signals pass through, and with `--terminal` the program has a terminal
//! of its own, the size of this one, which follows this one's ([`relay`], [`signals`]). The
//! program's environment is never this command's own, which runs here: it is the file the
//! command is named, which it takes first (`container_exec::Given`), and none without one; the
//! place gives it through a file in the container, never Incus's request nor a command line
//! (claim 13). Its containers are where its words say, a server's for each they leave out
//! (`koyo_place::Site`). It exits as the program did ([`exec`]).

pub mod exec;
mod relay;
pub mod signals;

use std::path::Path;
use std::process::ExitCode;

use koyo_place::{Config, HOME, INCUS, Shell, Site, WORK, container_exec};

use crate::blocking::Blocking;
use signals::Held;

/// The command that runs a program in a container, and its words, which a terminal of a
/// container's folder runs its program with (`container_exec::command`).
pub const CONTAINER: &str = container_exec::SUBCOMMAND;
const EXEC: &str = container_exec::EXEC;
const TERMINAL: &str = container_exec::TERMINAL;
const PLAIN: &str = container_exec::PLAIN;
const ENVIRONMENT: &str = container_exec::ENVIRONMENT;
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

/// Runs `koyo container`, given the words after it. The signals it passes on are held first,
/// before anything starts a thread.
pub fn main(args: impl Iterator<Item = String>, may: Blocking<'_>) -> ExitCode {
    let held = signals::hold();
    run(args, &held, may)
}

/// Runs `koyo container`, given the words after it, on the containers they say, with the signals
/// `held` held on this thread since before any thread started; and says how it ended, as the
/// command exits. The file of the program's environment is taken first, before Incus is asked
/// anything.
pub fn run(args: impl IntoIterator<Item = String>, held: &Held, may: Blocking<'_>) -> ExitCode {
    let (asked, file, site) = match parse(args) {
        Ok(parsed) => parsed,
        Err(usage) => return exec::failed(&usage),
    };
    let environment = match file {
        Some(file) => match container_exec::take(Path::new(&file)) {
            Ok(environment) => environment,
            Err(error) => {
                let why = format!("koyo container exec: can't take its environment's file: {error}");
                return exec::failed(&why);
            }
        },
        None => Config::new(),
    };
    exec::run(&site.places(), &asked, &environment, held, may)
}

/// Reads the words after `container`: what is asked, the file of the program's environment it's
/// named, if one, and where its containers are; an error is the usage.
pub fn parse(
    args: impl IntoIterator<Item = String>,
) -> Result<(Asked, Option<String>, Site), String> {
    let usage = || {
        format!(
            "usage: koyo {CONTAINER} {EXEC} [{INCUS} <socket>] [{WORK} <folder>] [{HOME} \
             <folder>] [{TERMINAL}] [{PLAIN}] [{ENVIRONMENT} <file>] {CWD} <folder> {END} \
             <program> [ARGS]"
        )
    };
    let amiss = |missing: String| format!("{}\n{missing}", usage());
    let mut args = args.into_iter();
    if args.next().as_deref() != Some(EXEC) {
        return Err(usage());
    }
    let (mut terminal, mut shell, mut environment, mut cwd) = (false, Shell::Login, None, None);
    let mut site = Site::server();
    loop {
        match args.next().as_deref() {
            Some(TERMINAL) => terminal = true,
            Some(PLAIN) => shell = Shell::Plain,
            Some(ENVIRONMENT) if environment.is_none() => {
                environment = Some(args.next().ok_or_else(usage)?);
            }
            Some(CWD) if cwd.is_none() => cwd = Some(args.next().ok_or_else(usage)?),
            Some(END) => break,
            Some(word) if site.take(word, &mut args).map_err(amiss)? => {}
            _ => return Err(usage()),
        }
    }
    let program: Vec<String> = args.collect();
    match cwd {
        Some(cwd) if !program.is_empty() => {
            let asked = Asked {
                terminal,
                shell,
                cwd,
                argv: program,
            };
            Ok((asked, environment, site))
        }
        _ => Err(usage()),
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(asked, Ok((expected.clone(), None, Site::server())));
        let given = "/var/lib/koyo/data/agents/koyo-environment-0";
        let asked = parse(words(&[
            "exec", "--plain", "--environment", given, "--cwd", folder, "--terminal", "--",
            "claude", "--", "-p",
        ]));
        let expected = Asked {
            terminal: true,
            shell: Shell::Plain,
            ..expected
        };
        assert_eq!(asked, Ok((expected, Some(given.to_owned()), Site::server())));
    }

    #[test]
    fn the_command_a_containers_terminal_runs_is_read_as_it_was_built() {
        let folder = "/srv/work/web";
        let program = words(&["bash", "--", "-l"]);
        let koyo = Path::new("/k/koyo");
        let site = Site {
            incus: "/srv/incus.sock".into(),
            layout: koyo_place::Layout {
                work: "/srv/work".to_owned(),
                home: "/srv/home".to_owned(),
                doors: None,
            },
        };
        let command =
            container_exec::command(koyo, &site, Path::new(folder), true, None, program.clone());
        let expected = Asked {
            terminal: true,
            shell: Shell::Login,
            cwd: folder.to_owned(),
            argv: program,
        };
        assert_eq!(command[1], CONTAINER);
        assert_eq!(parse(command.into_iter().skip(2)), Ok((expected, None, site)));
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
            &["exec", "--cwd", "/w/web", "--environment"],
            &["exec", "--cwd", "/w/web", "--work"],
            &["exec", "--environment", "/e/a", "--environment", "/e/b", "--cwd", "/w/web", "--", "sh"],
            &["exec", "--login", "--cwd", "/w/web", "--", "sh"],
            &["run", "--cwd", "/w/web", "--", "sh"],
        ] {
            let usage = parse(words(asked)).unwrap_err();
            assert!(usage.starts_with("usage: koyo container exec"), "{asked:?}");
        }
    }
}
