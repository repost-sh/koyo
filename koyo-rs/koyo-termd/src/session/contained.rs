//! A terminal whose folder is in a worktree's container (`docs/cloud.md` 3.3 and 5). Its program
//! runs there through `koyo container exec --terminal`, which runs in the terminal's PTY here, as
//! ssh would: its output, scrollback, size and signals pass through the helper, so the session
//! holds it as it holds any terminal. A chat's CLI, `koyo cli-chat run`, starts the CLI there
//! itself, and runs here as it is.
//!
//! The program's whole environment in the container is Koyo's own alone, never the server's: no
//! login environment, and no `PATH` of Koyo's copies, which the container's profile has; its
//! `SHELL` is the container's, which the PTY would otherwise take from the server's user. It
//! never reaches the helper's own environment, which runs here and starts with none: the daemon
//! writes it to a file of its own folder, which the helper takes (`container_exec::Given`), so
//! what a client asks a terminal to run with acts in its container alone. A chat's CLI, which
//! runs here as Koyo's own, starts with it. Its terminal resources are the container's own,
//! written in it at each start under `<home>/.koyo/terminal`, laid out as this machine's cache of
//! them is (`terminfo`, `resources`), and the container says whether its bash takes Ghostty's
//! script.
//! The shell is the base's bash, interactive, in the login shell the helper starts it in, which
//! has loaded the project's environment already.

use std::ffi::OsString;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use koyo_place::container_exec::{self, Given};
use koyo_place::{Config, Container, Exec, Place, Run};
use portable_pty::CommandBuilder;

use super::environment::{self, Resources};
use super::integration::{self, BashVersion};
use super::pty::{Command, Start};
use crate::host::Host;

/// Where Koyo's terminal resources are in a container, under its home.
const RESOURCES: &str = ".koyo/terminal";

/// What starts `start`'s program (or the base's shell when it names none) in `container`, in
/// the data folder here, with Koyo's environment alone: given to the helper in a file of the
/// daemon's own folder, or, for a chat's CLI, as its own.
pub(super) fn command(start: &Start<'_>, host: &Host, container: &Container) -> io::Result<Command> {
    let home = container.home();
    let scripts = PathBuf::from(format!("{home}/{RESOURCES}/resources"));
    let resources = Resources {
        terminfo: Some(format!("{home}/{RESOURCES}/terminfo")),
        integration: Some(scripts.clone()),
    };
    let place = Place::Container(container.clone());
    let shell = host.shell(&place).to_string_lossy().into_owned();
    let mut env = vec![("SHELL".to_owned(), shell.clone())];
    env.extend(environment::koyo_environment(start, host, &resources, std::iter::empty()));
    if start.chat.is_some() {
        let builder = builder(start.command.to_vec(), env, host);
        return Ok(Command { builder, given: None });
    }
    let asked = match start.command {
        [] => vec![shell],
        command => command.to_vec(),
    };
    let get = |key: &str| match key {
        "HOME" => Some(home.to_owned()),
        _ => start.env.get(key).cloned(),
    };
    let runs = |program: &str, script: &Path| runs_there(container, program, script);
    let mut injection = integration::inject(&asked, &scripts, get, runs);
    env.append(&mut injection.env);
    let program = injection.argv.unwrap_or(asked);
    let given = Given::write(&host.dir, &env.into_iter().collect())?;
    let site = host.places.site();
    let argv = container_exec::command(&host.koyo, &site, start.cwd, true, Some(&given), program);
    let builder = builder(argv, Vec::new(), host);
    Ok(Command {
        builder,
        given: Some(given),
    })
}

/// What starts `argv` in the data folder here, with the environment `env` alone.
fn builder(argv: Vec<String>, env: Vec<(String, String)>, host: &Host) -> CommandBuilder {
    let mut builder = CommandBuilder::from_argv(argv.into_iter().map(OsString::from).collect());
    builder.env_clear();
    for (key, value) in env {
        builder.env(key, value);
    }
    builder.cwd(&host.data_dir);
    builder
}

/// Whether the bash at `program` in `container` runs Ghostty's script at `script` there: it says
/// it is 4.4 or later, and the script is there. What can't be asked is logged, and is no.
fn runs_there(container: &Container, program: &str, script: &Path) -> bool {
    let printed = printed(container, &[program.to_owned(), "--version".to_owned()]);
    let version = match printed {
        Ok(printed) => BashVersion::parse(&printed),
        Err(error) => {
            log::warn!(
                "couldn't ask {program} in {} its version: {error}",
                container.name()
            );
            None
        }
    };
    version.is_some_and(BashVersion::integrates) && has(container, script)
}

/// What `argv` prints, run as Koyo's own in `container`, with nothing of Koyo's environment.
fn printed(container: &Container, argv: &[String]) -> io::Result<String> {
    let environment = Config::new();
    let exec = Exec {
        argv,
        cwd: "/",
        environment: &environment,
    };
    let Run {
        stdin,
        mut stdout,
        mut stderr,
        process,
    } = container.run(&exec).map_err(io::Error::other)?;
    drop(stdin);
    let mut printed = Vec::new();
    stdout.read_to_end(&mut printed)?;
    io::copy(&mut stderr, &mut io::sink())?;
    process.wait().map_err(io::Error::other)?;
    Ok(String::from_utf8_lossy(&printed).into_owned())
}

/// Whether the file `path` is in `container`; when it isn't, or can't be read, that's logged.
fn has(container: &Container, path: &Path) -> bool {
    let name = container.name();
    match path.to_str().map(|path| container.read(path)) {
        Some(Ok(Some(_))) => true,
        Some(Ok(None)) => {
            log::warn!("no bash integration at {} in {name}", path.display());
            false
        }
        Some(Err(error)) => {
            log::warn!("couldn't read {} in {name}: {error}", path.display());
            false
        }
        None => false,
    }
}

#[cfg(test)]
mod tests;
