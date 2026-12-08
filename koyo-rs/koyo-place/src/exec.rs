//! Koyo's own processes in a container, as Incus's exec starts them (`docs/cloud.md` 3.3): git,
//! a folder made, a file's size, each run plain, as its argv says, and waited on. Nothing signals
//! one: dropping its [`Process`] ends it, as Incus ends a process whose exec's control connection
//! closes (F06).

use koyo_incus::{Command, Config, IncusError, Input, Output};

use crate::{Container, GID, UID, USER};

/// A program to run in a container.
#[derive(Clone, Copy, Debug)]
pub struct Exec<'a> {
    /// The program and its arguments.
    pub argv: &'a [String],
    /// Its working folder, in the container.
    pub cwd: &'a str,
    /// The environment Koyo gives it; the container's `HOME`, `USER` and `LOGNAME` are set over
    /// it.
    pub environment: &'a Config,
}

/// Koyo's own exec, started: its standard streams apart, and its process.
pub struct Run {
    pub stdin: Input,
    pub stdout: Output,
    pub stderr: Output,
    pub process: Process,
}

/// A process an exec started, which ends of itself or when dropped.
pub struct Process {
    process: koyo_incus::Process,
}

impl Process {
    pub(crate) fn new(process: koyo_incus::Process) -> Process {
        Process { process }
    }

    /// Waits for the process to end, and says how it ended: its exit status, 128 and the
    /// signal's number for one a signal killed. Fails, with Incus's message, for a process Incus
    /// couldn't start.
    pub fn wait(&self) -> Result<i32, IncusError> {
        self.process.wait()
    }
}

impl Container {
    /// Runs `exec`'s argv as it is, its standard streams apart: Koyo's own work, which it waits
    /// on.
    pub fn run(&self, exec: &Exec<'_>) -> Result<Run, IncusError> {
        let command = self.command(exec.argv.to_vec(), exec.cwd, exec.environment);
        let started = self.incus.exec(&self.name, &command)?;
        Ok(Run {
            stdin: started.stdin,
            stdout: started.stdout,
            stderr: started.stderr,
            process: Process::new(started.process),
        })
    }

    /// The command that runs `argv` as `koyo`, in the folder `cwd`, with `environment` and the
    /// container's identity over it.
    pub(crate) fn command(&self, argv: Vec<String>, cwd: &str, environment: &Config) -> Command {
        let mut environment = environment.clone();
        let identity = [("HOME", self.layout.home.as_str()), ("USER", USER), ("LOGNAME", USER)];
        for (key, value) in identity {
            environment.insert(key.to_owned(), value.to_owned());
        }
        Command {
            argv,
            environment,
            user: UID,
            group: GID,
            cwd: cwd.to_owned(),
        }
    }
}
