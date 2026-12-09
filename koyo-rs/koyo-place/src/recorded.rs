//! The person's programs in a container (a terminal, a harness), which can be signalled
//! (`docs/cloud.md` 3.3, design 3).
//!
//! Their command line holds only fixed words of the place's, the paths of the file of their
//! environment (`given`) and of their pid record, and the program's own argv:
//!
//! - It begins with the first step, `/bin/sh -c '<given> && echo $$ >"$1" && shift && exec "$@"'
//!   <environment> <record>`, which reads and removes the environment's file, writes its process
//!   id to the record, `<records>/koyo-exec-<id>`, and becomes the program, so the id stays the
//!   program's. The record is removed once [`Running::wait`] has seen the process end, or when
//!   its [`Running`] is dropped, so no later signal reaches another process that has its id.
//! - A piped one starts in a session of its own, through `setsid -w`, so its program leads its
//!   own process group, which a signal reaches; a terminal's leads its terminal's session
//!   already. A piped one is a program whose group ends with it, a harness: once it has ended,
//!   [`Running::wait`] sends what is left of its group TERM before it removes the record, as the
//!   agent host ends a program's group here. A terminal's shell ends with its session. The
//!   person's scripts, whose services run on after them, are `script`'s.
//! - [`Shell::Login`] runs the program from `/bin/bash -l -c 'exec "$@"' bash`, after the
//!   profiles. A piped one starts that shell with its output on the error output and the
//!   program's output kept aside on fd 3, which the shell puts back before it becomes the
//!   program: what the profiles print never reaches the program's output.
//! - [`Shell::Plain`] runs the program straight from the first step, with the base's `PATH`.

use std::sync::atomic::{AtomicBool, Ordering};

use koyo_incus::{IncusError, Input, Output, Size, Window};

use crate::Container;
use crate::exec::{Exec, Process, command};
use crate::given::{RECORD, RECORD_PROFILE_ASIDE, SH, words};
use crate::signal::{self, SignalError, Target};

pub(crate) const BASH: &str = "/bin/bash";
pub(crate) const SETSID: &str = "/usr/bin/setsid";
/// A login shell's command, run once the profiles have been: it becomes the program.
pub(crate) const LOGIN: &str = r#"exec "$@""#;
/// [`LOGIN`], for a piped exec: the output put back first.
pub(crate) const LOGIN_PROFILE_ASIDE: &str = r#"exec 1>&3 3>&-; exec "$@""#;

/// What a program is started in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    /// A login shell, which loads the project's environment.
    Login,
    /// None, with the base's tools alone.
    Plain,
}

/// A piped exec that can be signalled, started: its standard streams apart, and its process.
pub struct Piped {
    pub stdin: Input,
    pub stdout: Output,
    pub stderr: Output,
    pub running: Running,
}

/// A terminal's exec, started: its terminal's two streams, and its process, whose window it
/// resizes.
pub struct Terminal {
    pub input: Input,
    pub output: Output,
    pub running: Running<Window>,
}

/// A process that can be signalled: what it ended with, and what reaches it, a signal and, for a
/// terminal's, its window's size. Dropping it ends the process, unless it has ended, as Incus
/// ends a process whose exec's control connection closes (F06), and removes its record.
pub struct Running<W = ()> {
    process: Process,
    window: W,
    container: Container,
    /// Its pid record's path in the container.
    record: String,
    target: Target,
    removed: AtomicBool,
}

impl<W> Running<W> {
    /// Waits for the process to end, and says how it ended: its exit status, 128 and the
    /// signal's number for one a signal killed; then, for a piped exec, sends what is left of its
    /// process group TERM, as the group ends with it, and removes its record. Fails, with Incus's
    /// message, for a process Incus couldn't start, a group it couldn't signal, or a record it
    /// couldn't remove.
    pub fn wait(&self) -> Result<i32, IncusError> {
        let status = self.process.wait()?;
        match self.target {
            Target::Group => signal::end_group(&self.container, &self.record)?,
            Target::Foreground => {}
        }
        self.remove_record()?;
        Ok(status)
    }

    /// Sends the signal named `name` (`TERM`, `INT`, `HUP`…), as the container's `kill` names
    /// it: to its terminal's foreground job for a terminal's exec, to its process group for a
    /// piped one. Fails once the process has been waited for, its record gone.
    pub fn signal(&self, name: &str) -> Result<(), SignalError> {
        signal::send(&self.container, &self.record, self.target, name)
    }

    fn remove_record(&self) -> Result<(), IncusError> {
        if self.removed.load(Ordering::Acquire) {
            return Ok(());
        }
        match self.container.incus.delete_file(&self.container.name, &self.record) {
            Err(error) if !error.is_not_found() => Err(error),
            _ => {
                self.removed.store(true, Ordering::Release);
                Ok(())
            }
        }
    }
}

impl Running<Window> {
    /// Gives the terminal `size`, which the program in it is told of.
    pub fn resize(&self, size: Size) -> Result<(), IncusError> {
        self.window.resize(size)
    }
}

impl<W> Drop for Running<W> {
    fn drop(&mut self) {
        drop(self.remove_record());
    }
}

impl Container {
    /// Starts `exec` in `shell`, its standard streams apart, its process able to be signalled: a
    /// program whose process group ends with it, a harness, so what it starts and leaves running
    /// ends once it has ([`Running::wait`]). The person's scripts, whose services run on, are
    /// [`Container::run_script`]'s.
    pub fn start(&self, exec: &Exec<'_>, shell: Shell) -> Result<Piped, IncusError> {
        let given = self.give(exec.environment)?;
        let record = self.exec_file();
        let mut argv = words(&[SETSID, "-w"]);
        argv.extend(recorded(exec, shell, (&given, &record), true));
        let command = command(argv, exec.cwd);
        let started = self.starting(&given, || self.incus.exec(&self.name, &command))?;
        Ok(Piped {
            stdin: started.stdin,
            stdout: started.stdout,
            stderr: started.stderr,
            running: self.running(started.process, (), record, Target::Group),
        })
    }

    /// Starts `exec` in `shell`, in a terminal of its own of `size`.
    pub fn start_terminal(
        &self,
        exec: &Exec<'_>,
        shell: Shell,
        size: Size,
    ) -> Result<Terminal, IncusError> {
        let given = self.give(exec.environment)?;
        let record = self.exec_file();
        let argv = recorded(exec, shell, (&given, &record), false);
        let command = command(argv, exec.cwd);
        let start = || self.incus.exec_terminal(&self.name, &command, size);
        let started = self.starting(&given, start)?;
        Ok(Terminal {
            input: started.input,
            output: started.output,
            running: self.running(started.process, started.window, record, Target::Foreground),
        })
    }

    fn running<W>(
        &self,
        process: koyo_incus::Process,
        window: W,
        record: String,
        target: Target,
    ) -> Running<W> {
        Running {
            process: Process::new(process),
            window,
            container: self.clone(),
            record,
            target,
            removed: AtomicBool::new(false),
        }
    }
}

/// The first step, given the files of the environment and the pid record, the shell `shell`
/// asks for, and `exec`'s program, for a piped exec or a terminal's.
fn recorded(exec: &Exec<'_>, shell: Shell, files: (&str, &str), piped: bool) -> Vec<String> {
    let (given, record) = files;
    let mut argv = match (shell, piped) {
        (Shell::Plain, _) => words(&[SH, "-c", RECORD, given, record]),
        (Shell::Login, true) => words(&[
            SH,
            "-c",
            RECORD_PROFILE_ASIDE,
            given,
            record,
            BASH,
            "-l",
            "-c",
            LOGIN_PROFILE_ASIDE,
            "bash",
        ]),
        (Shell::Login, false) => {
            words(&[SH, "-c", RECORD, given, record, BASH, "-l", "-c", LOGIN, "bash"])
        }
    };
    argv.extend_from_slice(exec.argv);
    argv
}
