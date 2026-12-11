//! How a command in a container is given the environment Koyo gives it (`docs/cloud.md` 3.3,
//! C9): never in Incus's exec request, whose environment Incus puts on the command line of the
//! process it runs the command with (`incusd forkexec … -- env NAME=value … -- cmd …`), which
//! every user of the server can read in its process list. The request carries none
//! (`koyo_incus::Command`). The place writes the environment instead, the container's `HOME`,
//! `USER` and `LOGNAME` set over it, to a file of `koyo`'s alone (mode 0600) in the layout's
//! records folder, through Incus's files API, under a name no other exec's has, which says
//! nothing of what it holds; and the command's first step, the base's `/bin/sh` with its builtins
//! and `rm`, opens the file, removes it, then reads it from what it opened, before anything else
//! runs. The command then goes on as its kind says: Koyo's own work becomes its program
//! ([`RUN`]), the person's programs record their process id first (`recorded`), and the person's
//! scripts start a login shell (`script`). When Incus refuses the exec, the place removes the
//! file itself.
//!
//! The records folder, `<home>/.koyo/exec`, is on the container's disk, where nothing its boot
//! does hides a file, as the `/tmp` a booting container mounts anew would. It's the container's,
//! made once, `koyo`'s alone (mode 0700) with Koyo's folder it's in, by whoever starts the
//! container for Koyo's execs, as it starts it ([`Container::make_records`]); an exec writes
//! straight into it.
//!
//! The file is a script of one `export` of every variable, each variable's name and value one
//! word quoted whole, so it only ever sets variables: a name the shell can't set fails the
//! command at its first step, the file gone already.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher as _, Hasher as _};
use std::sync::atomic::{AtomicU64, Ordering};

use koyo_incus::{Config, IncusError};

use crate::{Container, USER};

pub(crate) const SH: &str = "/bin/sh";

/// The first step, before `$then`: opens the file `$0` on fd 4, removes it, reads it from fd 4
/// into the shell's environment, and closes fd 4.
macro_rules! given {
    ($($then:tt)+) => {
        concat!(r#"exec 4<"$0" && /bin/rm -- "$0" && . /dev/fd/4 && exec 4<&- && "#, $($then)+)
    };
}

/// A login shell, `"$@"`, its output kept on fd 3 and the error output in its place, so what
/// the profiles print goes to the error output.
macro_rules! aside {
    () => {
        r#"exec "$@" 3>&1 1>&2"#
    };
}

/// Koyo's own work: the first step, then the program, `"$@"`.
pub(crate) const RUN: &str = given!(r#"exec "$@""#);
/// The person's programs: the first step, then the process's id recorded in the file `$1`, then
/// the program, the rest of `"$@"`, so the id stays the program's.
pub(crate) const RECORD: &str = given!(r#"echo $$ >"$1" && shift && exec "$@""#);
/// [`RECORD`], for a piped login shell: the output kept on fd 3 and the error output in its
/// place, so what the profiles print goes to the error output.
pub(crate) const RECORD_PROFILE_ASIDE: &str =
    given!(r#"echo $$ >"$1" && shift && exec "$@" 3>&1 1>&2"#);
/// The person's scripts: the first step, then the login shell, `"$@"`, its output kept on fd 3
/// and the error output in its place.
pub(crate) const PROFILE_ASIDE: &str = given!(aside!());
/// A login shell run where Koyo runs, with no first step: `"$@"`, its output kept on fd 3 and
/// the error output in its place.
pub(crate) const ASIDE: &str = aside!();

/// What a file the place writes for a command's first step may be read by: `koyo` alone.
const MODE: u32 = 0o600;
/// What the folders the place keeps an exec's files in may be read by: `koyo` alone.
const FOLDER: u32 = 0o700;

impl Container {
    /// Makes the folder Koyo's execs keep their files in, and Koyo's folder it's in, `koyo`'s
    /// alone, unless they're there: once, as the container is started for Koyo's execs, before
    /// its first.
    pub fn make_records(&self) -> Result<(), IncusError> {
        for folder in [self.layout.koyo(), self.layout.records()] {
            self.make_folder(&folder, FOLDER)?;
        }
        Ok(())
    }

    /// Writes `environment`, the container's identity set over it, to a new file of `koyo`'s
    /// alone in the records folder, for a command's first step to read and remove: its path.
    pub(crate) fn give(&self, environment: &Config) -> Result<String, IncusError> {
        let mut environment = environment.clone();
        let identity = [("HOME", self.layout.home.as_str()), ("USER", USER), ("LOGNAME", USER)];
        for (name, value) in identity {
            environment.insert(name.to_owned(), value.to_owned());
        }
        let path = self.exec_file();
        self.write(&path, script(&environment).as_bytes(), MODE)?;
        Ok(path)
    }

    /// Starts an exec, by `start`, whose first step reads and removes the file `given`; when
    /// Incus refuses it, no step will, and the file is removed here.
    pub(crate) fn starting<T>(
        &self,
        given: &str,
        start: impl FnOnce() -> Result<T, IncusError>,
    ) -> Result<T, IncusError> {
        start().inspect_err(|_| drop(self.remove(given)))
    }

    /// A new path for a file of an exec's, its environment or its pid record: in the layout's
    /// records folder, a name no other exec's file has, which says nothing of what it holds.
    pub(crate) fn exec_file(&self) -> String {
        static STARTED: AtomicU64 = AtomicU64::new(0);
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(STARTED.fetch_add(1, Ordering::Relaxed));
        format!("{}/koyo-exec-{:016x}", self.layout.records(), hasher.finish())
    }
}

/// `environment` as the script the first step reads: one `export` of every variable, a word of
/// its own line each, its name and value quoted whole.
fn script(environment: &Config) -> String {
    let words = environment.iter().map(|(name, value)| {
        let word = format!("{name}={value}").replace('\'', r"'\''");
        format!(" \\\n'{word}'")
    });
    format!("export{}\n", words.collect::<String>())
}

pub(crate) fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}
