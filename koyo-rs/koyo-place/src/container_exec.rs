//! `koyo container exec` (`docs/cloud.md` 3.3 and 5), which runs a program in the worktree
//! container its folder names from a process here, as ssh would: what a terminal here runs for a
//! folder in a container, which `koyo` answers. Its words, and the command that runs it:
//! `koyo container exec [--incus <socket>] [--work <folder>] [--home <folder>] [--terminal]
//! [--plain] [--environment <file>] --cwd <folder> -- <program> [<arg>...]`, the first three where
//! its containers are ([`Site`]), a server's for each left out, which whoever starts it passes
//! on as its own.
//!
//! The program's environment is never the command's own: the command runs on this machine, and
//! what its environment holds acts on it before it reads a word (a dynamic loader's variables
//! among it). Whoever starts it writes the program's environment to a file of its own folder,
//! one of Koyo's user's alone ([`Given`]), and names it after [`ENVIRONMENT`]; the command takes
//! the file, reading and removing it before anything else ([`take`]), and the place gives what
//! it held to the program through a file in the container, as it gives every exec's. Named no
//! file, the program is given no environment.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use koyo_incus::Config;

use crate::Site;

/// The subcommand of `koyo` that runs a program in a container, and its words.
pub const SUBCOMMAND: &str = "container";
pub const EXEC: &str = "exec";
/// The program has a terminal of its own, the size of the one the command runs in.
pub const TERMINAL: &str = "--terminal";
/// The program starts with the base's tools alone, not from a login shell ([`Shell`]).
///
/// [`Shell`]: crate::Shell
pub const PLAIN: &str = "--plain";
/// The file the program's environment is in, which the command takes ([`Given`]).
pub const ENVIRONMENT: &str = "--environment";
/// The program's folder, which names its container.
pub const CWD: &str = "--cwd";
/// What follows is the program and its arguments.
pub const END: &str = "--";

/// What a file of a program's environment may be read by: Koyo's user alone.
const MODE: u32 = 0o600;

/// What runs `program`, its argv, from a login shell in the folder `cwd`, in the container of
/// `site` that `cwd` is in: `koyo`, at `koyo`, asked to, with a terminal of its own when
/// `terminal`, its environment the one `given` holds, none without.
pub fn command(
    koyo: &Path,
    site: &Site,
    cwd: &Path,
    terminal: bool,
    given: Option<&Given>,
    program: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let koyo = koyo.to_string_lossy().into_owned();
    let mut argv = vec![koyo, SUBCOMMAND.to_owned(), EXEC.to_owned()];
    argv.extend(site.words());
    if terminal {
        argv.push(TERMINAL.to_owned());
    }
    if let Some(given) = given {
        argv.extend([ENVIRONMENT.to_owned(), given.path.to_string_lossy().into_owned()]);
    }
    argv.extend([CWD.to_owned(), cwd.to_string_lossy().into_owned(), END.to_owned()]);
    argv.extend(program);
    argv
}

/// A program's environment, in a file of Koyo's user's alone (mode 0600), in a folder of the
/// caller's own, under a name no other's has, which says nothing of what it holds: each variable
/// `NAME=value` and a NUL, as a process's environment is laid out. `koyo container exec`, named
/// it, takes it; what it hasn't taken goes with this, so a command that ended before it read the
/// file leaves nothing behind. Kept until the command has ended.
#[derive(Debug)]
pub struct Given {
    path: PathBuf,
}

impl Given {
    /// Writes `environment` to a new file in `folder`.
    pub fn write(folder: &Path, environment: &Config) -> io::Result<Given> {
        let path = folder.join(crate::fresh("koyo-environment"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(MODE)
            .open(&path)?;
        let given = Given { path };
        for (name, value) in environment {
            file.write_all(format!("{name}={value}\0").as_bytes())?;
        }
        Ok(given)
    }

    /// Its path, which the command is named.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Its path, the file handed on to the process that keeps the command, which removes it once
    /// the command ended: a terminal's holder, which outlives the daemon that wrote it.
    pub fn hand_on(self) -> PathBuf {
        let given = std::mem::ManuallyDrop::new(self);
        // SAFETY: `given` is never dropped nor used again, so its path is moved out of it once.
        unsafe { std::ptr::read(&raw const given.path) }
    }
}

impl Drop for Given {
    fn drop(&mut self) {
        drop(fs::remove_file(&self.path));
    }
}

/// The environment in the file at `path`, which is removed as it's read, before what it holds is
/// looked at: what `koyo container exec` does with the file it's named, first.
pub fn take(path: &Path) -> io::Result<Config> {
    let read = fs::read(path);
    fs::remove_file(path)?;
    let text = String::from_utf8(read?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
    let variables = text.strip_suffix('\0').map_or(Vec::new(), |text| text.split('\0').collect());
    variables
        .into_iter()
        .map(|variable| match variable.split_once('=') {
            Some((name, value)) if !name.is_empty() => Ok((name.to_owned(), value.to_owned())),
            _ => Err(invalid("its environment has a variable with no name")),
        })
        .collect()
}
