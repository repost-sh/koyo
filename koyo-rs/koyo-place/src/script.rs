//! The person's scripts in a container, a project's `install` and `start` (`docs/cloud.md` 3.5),
//! which Koyo runs and waits on. One runs from a login shell, which loads the project's
//! environment, what the profiles print on its error output. Nothing signals it, and nothing
//! ends with it: what it starts and leaves running is the person's, as `start` must return
//! leaving its services running, and they run on after it. A program whose process group ends
//! with it, a harness, is [`Container::start`]'s. Koyo's own program, run in a container, runs
//! a program of the person's from the same login shell there ([`login_here`]).

use koyo_incus::IncusError;

use crate::Container;
use crate::exec::{Exec, Run, command};
use crate::given::{ASIDE, PROFILE_ASIDE, SH, words};
use crate::recorded::{BASH, LOGIN_PROFILE_ASIDE};

/// The argv that runs `argv` from a login shell where it runs, as [`Container::run_script`] runs
/// one in a container: what the profiles print goes to the error output, and the program's
/// output alone to the output.
pub fn login_here(argv: &[&str]) -> Vec<String> {
    let login = [BASH, "-l", "-c", LOGIN_PROFILE_ASIDE, "bash"];
    words(&[&[SH, "-c", ASIDE, "sh"][..], &login[..], argv].concat())
}

impl Container {
    /// Runs the person's script, `exec`'s program (`bash -c <script>`), from a login shell, its
    /// standard streams apart, for Koyo to wait on: what it starts and leaves running runs on
    /// after it has ended. Dropping its process before then ends the script alone, as Incus ends
    /// a process whose exec's control connection closes (F06).
    pub fn run_script(&self, exec: &Exec<'_>) -> Result<Run, IncusError> {
        let given = self.give(exec.environment)?;
        let login = [BASH, "-l", "-c", LOGIN_PROFILE_ASIDE, "bash"];
        let mut argv = words(&[&[SH, "-c", PROFILE_ASIDE, &given][..], &login[..]].concat());
        argv.extend_from_slice(exec.argv);
        let command = command(argv, exec.cwd);
        let started = self.starting(&given, || self.incus.exec(&self.name, &command))?;
        Ok(Run::new(started))
    }
}
