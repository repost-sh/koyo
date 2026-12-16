//! Where this install of Koyo keeps its programs (`docs/remote.md` 7.5), and how a version is put
//! in place. Other programs keep a program's path (an agent's hooks and MCP command, a chat's
//! command, a service manager's job), so the path handed them is one that stays the same across
//! versions, and one rule gives it for Koyo's program and the agent host's alike ([`beside`]):
//! through the link `<root>/current` to the build that runs, `<root>/versions/<release>-<commit>`
//! ([`folder`]). On Linux that folder holds `koyo`, `koyo-agent-host` and the Editor's server,
//! unpacked by an update; on a Mac it holds `Koyo.app`, a clone of the bundle the app runs from,
//! in its data folder's `install` (`mac`), so no job names a place the person may move, delete
//! or replace. No job ever names a build, so switching builds is one flip of that link and a
//! restart. State is in the data folder the daemons use, never in a build.
//!
//! On Linux a build arrives unpacked as `<root>/versions/<release>-<commit>.partial`. Its own
//! `koyo install` checks that its programs run, renames the folder to `<release>-<commit>`, which
//! marks it complete (`docs/remote.md` 8.3), and flips `current` to it in one rename. Run again,
//! from either folder, it does what's left and no more. The word is Linux's alone: a Mac's app
//! keeps its install as it launches (`mac::at_launch`).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use crate::blocking::Blocking;

/// The command's word.
pub const INSTALL: &str = "install";
/// The folder an install keeps each version in.
const VERSIONS: &str = "versions";
/// The link to the version that runs.
const CURRENT: &str = "current";
/// What a version's folder is called after, until it's complete.
const PARTIAL: &str = ".partial";
/// The programs a version holds, what each is run with, and what it says then, which shows it
/// runs here: Koyo's and the agent host's usage, run with nothing, and the version of the Node
/// the Editor's server runs in.
const PROGRAMS: [(&str, &[&str], Says); 3] = [
    ("koyo", &[], Says::Usage("usage: koyo ")),
    ("koyo-agent-host", &[], Says::Usage("usage: koyo-agent-host ")),
    ("editor-server/lib/node", &["--version"], Says::Version),
];

/// What a program of a version says that shows it runs.
#[derive(Clone, Copy)]
enum Says {
    /// Its usage, somewhere in what it says.
    Usage(&'static str),
    /// Its version, `v` and its number, first.
    Version,
}

impl Says {
    /// Whether `said` shows it.
    fn shown(self, said: &str) -> bool {
        match self {
            Says::Usage(usage) => said.contains(usage),
            Says::Version => said.trim_start().starts_with('v'),
        }
    }

    /// What it was to say.
    fn what(self) -> &'static str {
        match self {
            Says::Usage(_) => "its usage",
            Says::Version => "its version",
        }
    }
}

/// The path of this program that stays the same across versions.
pub fn program() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    let executable = linked(executable);
    #[cfg(target_os = "macos")]
    let executable = mac::installed(executable)?;
    Ok(executable)
}

/// The program called `name` that this install keeps beside its own, at the path that stays
/// the same across versions: the agent host's, through `current` on a Mac or Linux alike.
pub fn beside(name: &str) -> io::Result<PathBuf> {
    Ok(program()?.with_file_name(name))
}

/// The path through `current` of `executable`, as `current_exe` reads on Linux, where it
/// resolves links: `<root>/current/<name>` for `<root>/versions/<folder>/<name>`. Any other is
/// a program of its own, a build in a checkout's `target/` among them, whose path is the one it
/// keeps.
#[cfg(any(target_os = "linux", test))]
fn linked(executable: PathBuf) -> PathBuf {
    match (Root::of(&executable), executable.file_name()) {
        (Some((root, _)), Some(name)) => root.current().join(name),
        _ => executable,
    }
}

/// A Linux install's folder: its versions, and the link to the one that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root(PathBuf);

impl Root {
    pub fn at(path: impl Into<PathBuf>) -> Root {
        Root(path.into())
    }

    /// The install `executable` is a program of, `<root>/versions/<folder>/<name>`, and the
    /// name of its version's folder; `None` for a program that isn't in one.
    pub fn of(executable: &Path) -> Option<(Root, String)> {
        let folder = executable.parent()?;
        let versions = folder.parent()?;
        if versions.file_name()? != VERSIONS {
            return None;
        }
        let name = folder.file_name()?.to_str()?.to_owned();
        Some((Root(versions.parent()?.to_owned()), name))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn versions(&self) -> PathBuf {
        self.0.join(VERSIONS)
    }

    /// The folder of `version`, complete.
    pub fn version(&self, version: &str) -> PathBuf {
        self.versions().join(version)
    }

    /// The folder `version` is unpacked into, until it's complete.
    pub fn partial(&self, version: &str) -> PathBuf {
        self.versions().join(format!("{version}{PARTIAL}"))
    }

    /// The link to the version that runs.
    pub fn current(&self) -> PathBuf {
        self.0.join(CURRENT)
    }

    /// The version `current` names; `None` before the first is installed.
    pub fn running(&self, _: Blocking<'_>) -> io::Result<Option<String>> {
        let target = match fs::read_link(self.current()) {
            Ok(target) => target,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let version = (target.strip_prefix(VERSIONS).ok())
            .and_then(|version| version.to_str())
            .filter(|version| !version.is_empty() && !version.contains('/'));
        Ok(version.map(str::to_owned))
    }

    /// Removes what an install or an update left unfinished: each version's folder not yet
    /// complete.
    pub fn remove_partials(&self, _: Blocking<'_>) -> io::Result<()> {
        let entries = match fs::read_dir(self.versions()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            if entry.file_name().to_string_lossy().ends_with(PARTIAL) {
                fs::remove_dir_all(entry.path())?;
            }
        }
        Ok(())
    }
}

/// Runs `koyo install` as Koyo's `release`, given the words after it, which are none: puts the
/// version this program is in place, and says so on the standard output; why it couldn't, on
/// the standard error, with a failing exit.
pub fn main(args: impl Iterator<Item = String>, release: &str, may: Blocking<'_>) -> ExitCode {
    let ran = install_this(args, release, may);
    match ran {
        Ok(()) => {
            let _ = writeln!(io::stdout(), "Koyo {release} is installed.");
            ExitCode::SUCCESS
        }
        Err(sentence) => {
            let _ = writeln!(io::stderr(), "{sentence}");
            ExitCode::FAILURE
        }
    }
}

/// Puts in place the version this program, Koyo's `release`, is in, and, on Linux, writes again
/// the daemons' jobs another release wrote ([`rewrite_jobs`]).
fn install_this(
    mut args: impl Iterator<Item = String>,
    release: &str,
    may: Blocking<'_>,
) -> Result<(), String> {
    if args.next().is_some() {
        return Err(format!("usage: koyo {INSTALL}"));
    }
    let executable = std::env::current_exe()
        .map_err(|error| format!("Koyo can't tell where its own program is: {error}."))?;
    let build = folder(release, crate::COMMIT);
    let unpacked = Root::of(&executable).filter(|(_, unpacked)| {
        *unpacked == build || unpacked.strip_suffix(PARTIAL) == Some(build.as_str())
    });
    let Some((root, _)) = unpacked else {
        return Err(format!(
            "koyo {INSTALL} puts in place a build unpacked as versions/{build}{PARTIAL}, \
             and this one runs from {}.",
            executable.display()
        ));
    };
    install(&root, &build, may)?;
    #[cfg(target_os = "linux")]
    rewrite_jobs(may)?;
    Ok(())
}

/// Writes again this install's daemons' jobs registered as another release wrote them, for the
/// restart an update follows its install with to run each as this release says.
#[cfg(target_os = "linux")]
fn rewrite_jobs(may: Blocking<'_>) -> Result<(), String> {
    let (daemons, manager) = crate::daemons::All::of_this_user(may)?;
    (daemons.rewrite_stale(&manager, may))
        .map_err(|error| format!("Koyo couldn't write its daemons' jobs again: {error}."))
}

/// The folder, under `versions`, a build of Koyo `release` made from `commit` is installed in:
/// two builds of one release are two folders, as an update between them needs.
pub fn folder(release: &str, commit: &str) -> String {
    format!("{release}-{commit}")
}

/// Puts `version` in place in `root`: its folder checked and marked complete, when it isn't
/// yet, and `current` flipped to it.
pub fn install(root: &Root, version: &str, may: Blocking<'_>) -> Result<(), String> {
    let partial = root.partial(version);
    let complete = root.version(version);
    let failed = |error: io::Error| format!("Koyo {version} couldn't be put in place: {error}.");
    if partial.is_dir() {
        runs(&partial, may).map_err(|why| format!("Koyo {version} doesn't run here: {why}"))?;
        if complete.is_dir() {
            fs::remove_dir_all(&partial).map_err(failed)?;
        } else {
            fs::rename(&partial, &complete).map_err(failed)?;
        }
    } else if !complete.is_dir() {
        return Err(format!(
            "Koyo {version} isn't unpacked in {}.",
            root.versions().display()
        ));
    }
    flip(root, version, may).map_err(failed)
}

/// Checks each of the programs in `folder` runs here: each says what shows it does. Why one
/// doesn't, a sentence.
fn runs(folder: &Path, _: Blocking<'_>) -> Result<(), String> {
    for (name, args, says) in PROGRAMS {
        let ran = Command::new(folder.join(name))
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("{name} won't start: {error}."))?;
        let said = [ran.stdout, ran.stderr].concat();
        let said = String::from_utf8_lossy(&said);
        if !says.shown(&said) {
            let first = said.lines().next().unwrap_or("nothing");
            return Err(format!("{name} answered {first:?}, not {}.", says.what()));
        }
    }
    Ok(())
}

/// Points `current` at `version`, in one rename of a new link over it, so at every instant it
/// names one whole version or the other.
pub(crate) fn flip(root: &Root, version: &str, may: Blocking<'_>) -> io::Result<()> {
    let target = Path::new(VERSIONS).join(version);
    if root.running(may)?.as_deref() == Some(version) {
        return Ok(());
    }
    let next = root
        .path()
        .join(format!(".{CURRENT}.{}", std::process::id()));
    if let Err(error) = fs::remove_file(&next)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    std::os::unix::fs::symlink(&target, &next)?;
    fs::rename(&next, root.current())
}

#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(test)]
mod tests;
