//! The person's programs in a container (a terminal, a harness), which can be signalled
//! (`docs/cloud.md` 3.3, design 3).
//!
//! Their command line holds only fixed words of the place's, the path of their pid record, and
//! the program's own argv:
//!
//! - It begins with the pid recorder, `/bin/sh -c 'echo $$ >"$0" && exec "$@"' <record>`, which
//!   writes its process id to `<records>/koyo-exec-<id>` and becomes the program, so the id stays
//!   the program's. The record is removed once [`Running::wait`] has seen the process end, or
//!   when its [`Running`] is dropped, so no later signal reaches another process that has its id.
//! - A piped one starts in a session of its own, through `setsid -w`, so its program leads its
//!   own process group, which a signal reaches; a terminal's leads its terminal's session
//!   already. Once a piped program has ended, [`Running::wait`] sends what is left of its group
//!   TERM before it removes the record, as the agent host ends a program's group here: what the
//!   program started and left running ends with it. A terminal's shell ends with its session.
//! - [`Shell::Login`] runs the program from `/bin/bash -l -c 'exec "$@"' bash`, after the
//!   profiles. A piped one starts that shell with its output on the error output and the
//!   program's output kept aside on fd 3, which the shell puts back before it becomes the
//!   program: what the profiles print never reaches the program's output.
//! - [`Shell::Plain`] runs the program straight from the recorder, with the base's `PATH`.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher as _, Hasher as _};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use koyo_incus::{IncusError, Input, Output, Size, Window};

use crate::Container;
use crate::exec::{Exec, Process};
use crate::signal::{self, SignalError, Target};

const SH: &str = "/bin/sh";
const BASH: &str = "/bin/bash";
const SETSID: &str = "/usr/bin/setsid";
/// Records the process's id in the file `$0`, then becomes the program, `"$@"`.
const RECORD: &str = r#"echo $$ >"$0" && exec "$@""#;
/// [`RECORD`], for a piped login shell: the output kept on fd 3 and the error output in its
/// place, so what the profiles print goes to the error output.
const RECORD_PROFILE_ASIDE: &str = r#"echo $$ >"$0" && exec "$@" 3>&1 1>&2"#;
/// A login shell's command, run once the profiles have been: it becomes the program.
const LOGIN: &str = r#"exec "$@""#;
/// [`LOGIN`], for a piped exec: the output put back first.
const LOGIN_PROFILE_ASIDE: &str = r#"exec 1>&3 3>&-; exec "$@""#;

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
    /// process group TERM, and removes its record. Fails, with Incus's message, for a process
    /// Incus couldn't start, a group it couldn't signal, or a record it couldn't remove.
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
    /// Starts `exec` in `shell`, its standard streams apart, its process able to be signalled.
    pub fn start(&self, exec: &Exec<'_>, shell: Shell) -> Result<Piped, IncusError> {
        let record = self.record();
        let mut argv = words(&[SETSID, "-w"]);
        argv.extend(recorded(exec, shell, &record, true));
        let command = self.command(argv, exec.cwd, exec.environment);
        let started = self.incus.exec(&self.name, &command)?;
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
        let record = self.record();
        let argv = recorded(exec, shell, &record, false);
        let command = self.command(argv, exec.cwd, exec.environment);
        let started = self.incus.exec_terminal(&self.name, &command, size)?;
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

    /// A new pid record's path: a name no other exec's has, in the layout's records folder.
    fn record(&self) -> String {
        static STARTED: AtomicU64 = AtomicU64::new(0);
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(STARTED.fetch_add(1, Ordering::Relaxed));
        format!("{}/koyo-exec-{:016x}", self.layout.records, hasher.finish())
    }
}

/// The recorder, the shell `shell` asks for, and `exec`'s program, for a piped exec or a
/// terminal's.
fn recorded(exec: &Exec<'_>, shell: Shell, record: &str, piped: bool) -> Vec<String> {
    let mut argv = match (shell, piped) {
        (Shell::Plain, _) => words(&[SH, "-c", RECORD, record]),
        (Shell::Login, true) => words(&[
            SH,
            "-c",
            RECORD_PROFILE_ASIDE,
            record,
            BASH,
            "-l",
            "-c",
            LOGIN_PROFILE_ASIDE,
            "bash",
        ]),
        (Shell::Login, false) => {
            words(&[SH, "-c", RECORD, record, BASH, "-l", "-c", LOGIN, "bash"])
        }
    };
    argv.extend_from_slice(exec.argv);
    argv
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}
