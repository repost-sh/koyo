//! A program run in a worktree's container, as `koyo container exec` runs it: with the
//! environment it is given, whole, and its input, output and signals passed through
//! ([`super::relay`]). The command exits as the program did: with its status, 128 and the
//! signal's number for one a signal killed, and 127 for a program the container hasn't, as the
//! container's shell says; and with [`FAILED`], saying why, when it couldn't run the program or
//! learn how it ended: a folder outside the work folder, or Incus's failure in its words.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use koyo_place::{Config, Container, Exec, IncusError, Place, Places};

use super::signals::Held;
use super::{Asked, relay};
use crate::blocking::Blocking;

/// What the command exits with when the program didn't run, or how it ended isn't known: the
/// status `env` and `docker run` exit with when they fail themselves, beside 126 and 127, which
/// are the program's.
pub const FAILED: u8 = 125;

/// Why the program didn't run, or how it ended isn't known.
#[derive(Debug)]
pub(super) enum Failure {
    /// Incus refused or failed the exec, or couldn't say how it ended.
    Incus(IncusError),
    /// This machine's side of it: what failed, and why.
    Here(&'static str, io::Error),
    /// A variable of the environment whose name or value isn't UTF-8, which the place's file of
    /// it can't carry.
    Environment(OsString),
}

/// Runs `asked` in the container of `places` its folder names, its environment `environment`,
/// with the signals `held` held on this thread since before any thread started; and says how
/// it ended, as the command exits.
pub(super) fn run(
    places: &Places,
    asked: &Asked,
    environment: impl IntoIterator<Item = (OsString, OsString)>,
    held: &Held,
    may: Blocking<'_>,
) -> ExitCode {
    match places.of(Path::new(&asked.cwd)) {
        Place::Container(container) => within(&container, asked, environment, held, may),
        Place::Here => failed(&format!(
            "koyo container exec: {} isn't in a worktree's container",
            asked.cwd
        )),
    }
}

/// Runs `asked` in `container`, as [`run`] does.
pub(crate) fn within(
    container: &Container,
    asked: &Asked,
    environment: impl IntoIterator<Item = (OsString, OsString)>,
    held: &Held,
    may: Blocking<'_>,
) -> ExitCode {
    let ended = config(environment).and_then(|environment| {
        let exec = Exec {
            argv: &asked.argv,
            cwd: &asked.cwd,
            environment: &environment,
        };
        if asked.terminal {
            relay::terminal(container, &exec, asked.shell, held, may)
        } else {
            relay::piped(container, &exec, asked.shell, held, may)
        }
    });
    match ended {
        Ok(status) => u8::try_from(status).map_or_else(
            |_| failed(&format!("koyo container exec: Incus said it ended {status}")),
            ExitCode::from,
        ),
        Err(failure) => failed(&format!("koyo container exec: {failure}")),
    }
}

/// Says `sentence` on the error output, and exits with [`FAILED`].
pub(super) fn failed(sentence: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "{sentence}");
    ExitCode::from(FAILED)
}

/// `environment` as the place gives it to the program.
fn config(environment: impl IntoIterator<Item = (OsString, OsString)>) -> Result<Config, Failure> {
    environment
        .into_iter()
        .map(|(name, value)| match (name.into_string(), value.into_string()) {
            (Ok(name), Ok(value)) => Ok((name, value)),
            (Ok(name), Err(_)) => Err(Failure::Environment(name.into())),
            (Err(name), _) => Err(Failure::Environment(name)),
        })
        .collect()
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Incus(error) => write!(f, "{error}"),
            Failure::Here(what, error) => write!(f, "{what}: {error}"),
            Failure::Environment(name) => write!(
                f,
                "its environment's {} isn't UTF-8, which the container can't be given",
                name.display()
            ),
        }
    }
}

impl From<IncusError> for Failure {
    fn from(error: IncusError) -> Failure {
        Failure::Incus(error)
    }
}
