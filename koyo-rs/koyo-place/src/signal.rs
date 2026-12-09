//! A signal to a process in a container (`docs/cloud.md` 3.3, design 3).
//!
//! Exec's own signal reaches only the process it started (F06), so a signal is a second, plain
//! exec of `/bin/sh` that reads the first's pid record and sends it by name, with the
//! container's own numbers: to a terminal's foreground job, the process group its terminal says
//! is in front (`tpgid`, the sixth field after the command's name in `/proc/<pid>/stat`), as a
//! signal to a terminal here reaches its job; to a piped exec's own process group, which
//! `setsid` made it lead. The signal's exec is given no environment. Once the process has been
//! waited for, or dropped, its record is gone, and the signal fails at its first step.
//!
//! A piped exec's group is sent TERM once its program has ended, before its record is removed:
//! what the program left running in it ends too. That signal's exec refusing is the group's end
//! already: `kill` reaching nothing left, or nothing `koyo` may signal (a process the program
//! left running as another user), or no record, when the program never started.

use std::fmt;
use std::io::{self, Read as _};

use koyo_incus::{Cause, IncusError};

use crate::Container;
use crate::exec::command;

/// Sends the signal named `$0` to the foreground process group of the terminal of the process
/// whose id the file `$1` holds.
const FOREGROUND: &str = concat!(
    r#"read -r p <"$1" && read -r s <"/proc/$p/stat" && "#,
    r#"set -- ${s##*) } && kill -s "$0" -- "-$6""#,
);
/// Sends the signal named `$0` to the process group of the process whose id the file `$1`
/// holds, which leads it.
const GROUP: &str = r#"read -r p <"$1" && kill -s "$0" -- "-$p""#;

/// What a signal reaches.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Target {
    /// The process's own process group.
    Group,
    /// The foreground job of the process's terminal.
    Foreground,
}

/// A signal that wasn't sent.
#[derive(Debug)]
pub enum SignalError {
    /// Incus couldn't run the exec that sends it.
    Incus(IncusError),
    /// That exec's error output couldn't be read.
    Read(io::Error),
    /// That exec couldn't send it: its exit status, and what it said.
    Unsent { status: i32, said: String },
}

/// Sends the signal named `name` to `target` of the process whose id the file `record` in
/// `container` holds.
pub(crate) fn send(
    container: &Container,
    record: &str,
    target: Target,
    name: &str,
) -> Result<(), SignalError> {
    let script = match target {
        Target::Group => GROUP,
        Target::Foreground => FOREGROUND,
    };
    let argv = Vec::from(["/bin/sh", "-c", script, name, record].map(str::to_owned));
    let command = command(argv, "/");
    let sending = container.incus.exec(&container.name, &command)?;
    drop(sending.stdin);
    drop(sending.stdout);
    let mut said = String::new();
    let mut stderr = sending.stderr;
    stderr.read_to_string(&mut said).map_err(SignalError::Read)?;
    match sending.process.wait()? {
        0 => Ok(()),
        status => Err(SignalError::Unsent { status, said }),
    }
}

/// Sends TERM to what is left of the process group that the process whose id the file `record`
/// in `container` holds led, once that process has ended. Fails only when Incus couldn't run the
/// signal's exec to its end.
pub(crate) fn end_group(container: &Container, record: &str) -> Result<(), IncusError> {
    match send(container, record, Target::Group, "TERM") {
        Ok(()) | Err(SignalError::Unsent { .. }) => Ok(()),
        Err(SignalError::Incus(error)) => Err(error),
        Err(SignalError::Read(error)) => Err(IncusError {
            operation: format!("end the process group of {record} in instance {}", container.name),
            cause: Cause::Connection {
                kind: error.kind(),
                detail: error.to_string(),
            },
        }),
    }
}

impl From<IncusError> for SignalError {
    fn from(error: IncusError) -> SignalError {
        SignalError::Incus(error)
    }
}

impl fmt::Display for SignalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignalError::Incus(error) => write!(f, "signal: {error}"),
            SignalError::Read(error) => write!(f, "signal: its exec's error output: {error}"),
            SignalError::Unsent { status, said } => {
                write!(f, "signal: its exec exited {status}: {}", said.trim_end())
            }
        }
    }
}

impl std::error::Error for SignalError {}
