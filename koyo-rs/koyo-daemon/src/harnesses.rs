//! The harnesses on a machine: the agents' command lines Koyo starts (`docs/hosts.md` 5.2),
//! Claude Code, Antigravity, Gemini, `SpaceXSI` and `OpenCode`, each found and its version read by one rule,
//! here, which the gateway, as it records and installs them, and the agent host, as it starts
//! them, both follow. The gateway calls it; the agent host runs `koyo harnesses`
//! (`koyo_host::Command::Harnesses`), which prints what it finds and where it looked
//! ([`Lookup`]). Each harness, by its word and its name, is `koyo_chat_api::harness`'s, which the
//! app names and shows each by, and the phone names each by.
//!
//! On a host a harness is Koyo's own copy and nothing else ([`Copies`]). On a main machine
//! ([`Role`]) it is where Koyo's setting for it says, in what the agent host's folder says the
//! machine runs (`crate::agent_host::machine_file`), when that's a program; else the first
//! program of its name on the login `PATH` ([`crate::login`]); else where its own installer puts
//! it under the home. Its version is the first `x.y.z` its `--version` prints (`version`), read
//! again whenever its file changes, a copy's run as a process started on the host is. How a copy
//! is kept on a host, its installer and what that needs among it, is `copies`; what a device
//! records of each harness it has, and of bringing a host's copy to its main machine's version,
//! `record`.

mod copies;
pub mod record;
mod version;

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use koyo_chat_api::harness::Harness;
use koyo_chat_api::methods::Machine;
use serde::{Deserialize, Serialize};

use crate::agent_host;

pub use copies::{Copies, CopiesGiven, HostCopy, Installer, NotOnHosts, Role, copy, on_hosts};
pub use version::{Stamp, Versions, version_in};

/// The name of `harness`'s program.
fn program(harness: Harness) -> &'static str {
    match harness {
        Harness::Claude => "claude",
        Harness::Antigravity => "agy",
        Harness::Gemini => "gemini",
        Harness::Grok => "grok",
        Harness::Opencode => "opencode",
    }
}

/// Koyo's setting of `harness`'s path in what the machine runs, `machine`; none where it's unset.
fn setting(harness: Harness, machine: &Machine) -> Option<PathBuf> {
    let setting = match harness {
        Harness::Claude => &machine.claude_path,
        Harness::Antigravity => &machine.antigravity_path,
        Harness::Gemini => &machine.gemini_path,
        Harness::Grok => &machine.grok_path,
        Harness::Opencode => &machine.opencode_path,
    };
    (setting.as_deref())
        .filter(|setting| !setting.is_empty())
        .map(PathBuf::from)
}

/// Where `harness`'s own installer puts it under the home, in the order looked in: Claude Code's
/// `install.sh` and its older local install, `OpenCode`'s `install` and Antigravity's
/// `install.sh`, the one its installer puts it at now first. Gemini's is npm, which puts it in
/// npm's own folder, on the `PATH` wherever npm is.
pub(crate) const fn places(harness: Harness) -> &'static [&'static str] {
    match harness {
        Harness::Claude => &[".local/bin/claude", ".claude/local/claude"],
        Harness::Antigravity => &[".local/bin/agy"],
        Harness::Gemini => &[],
        Harness::Grok => &[".local/bin/grok", ".grok/bin/grok"],
        Harness::Opencode => &[".opencode/bin/opencode"],
    }
}

/// Where `harness` may be, in the order it's looked for: `setting`, the login `PATH` of `login`,
/// then where its own installer puts it under `login`'s home, when it has one ([`home`]).
pub fn candidates(
    harness: Harness,
    setting: Option<&Path>,
    login: &[(OsString, OsString)],
) -> Vec<PathBuf> {
    let home = home(login);
    let installed = (home.iter())
        .flat_map(|home| places(harness).iter().map(move |place| home.join(place)));
    let mut candidates: Vec<PathBuf> = Vec::new();
    let on_path = path_dirs(login).map(|dir| dir.join(program(harness)));
    for candidate in setting.map(Path::to_owned).into_iter().chain(on_path).chain(installed) {
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    candidates
}

/// Where `harness` is on the machine of the data folder `data`, which is `role` to the
/// harnesses, its login environment `login`, and its version as `versions` keeps it, read in the
/// environment a harness found there runs in; with where it was looked for, in order. On a host,
/// Koyo's copy alone; on a main machine, Koyo's setting in that folder first, read once, then the
/// login `PATH`, then where its installer puts it. It's the first of those that's a program.
pub fn find(
    harness: Harness,
    data: &Path,
    role: Role<'_>,
    login: &[(OsString, OsString)],
    versions: &mut Versions,
) -> Lookup {
    let (sought, setting, runs_in) = match role {
        Role::Main => {
            let setting = setting_in(harness, data);
            (candidates(harness, setting.as_deref(), login), setting, login)
        }
        Role::Host { environment } => {
            let copy = Copies::in_data(data).program(harness);
            (copy.into_iter().collect(), None, environment)
        }
    };
    let executable = sought.iter().find(|path| runs(path)).cloned();
    if let Some(setting) = setting.filter(|setting| executable.as_ref() != Some(setting)) {
        log::warn!(
            "Koyo's {harness} path {} isn't a program; looking where its installer puts it",
            setting.display()
        );
    }
    let found = executable.map(|executable| Found {
        version: versions.of(&executable, runs_in),
        executable,
    });
    Lookup { found, sought }
}

/// Koyo's setting of `harness`'s path, as what the data folder `data`'s agent host says the
/// machine runs; none with no file, or one that doesn't read, which is logged.
fn setting_in(harness: Harness, data: &Path) -> Option<PathBuf> {
    let path = agent_host::machine_file(&agent_host::dir(data));
    let text = match std::fs::read(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            log::warn!("couldn't read {}: {error}", path.display());
            return None;
        }
    };
    let machine: Machine = serde_json::from_slice(&text)
        .inspect_err(|error| log::warn!("{} doesn't read: {error}", path.display()))
        .ok()?;
    setting(harness, &machine)
}

/// A harness where it was found, and its version, `None` when it printed none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub executable: PathBuf,
    pub version: Option<String>,
}

/// What a look for a harness found, `None` where it's nowhere, and where it looked, in order: a
/// harness found nowhere is found nowhere again until one of those paths, or Koyo's setting of
/// where it is, changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lookup {
    pub found: Option<Found>,
    pub sought: Vec<PathBuf>,
}

/// The first program called `program` on `login`'s `PATH`.
pub fn on_path(program: &str, login: &[(OsString, OsString)]) -> Option<PathBuf> {
    path_dirs(login)
        .map(|dir| dir.join(program))
        .find(|path| runs(path))
}

/// The value of `name` in `login`.
fn var<'a>(login: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsStr> {
    (login.iter())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_os_str())
}

/// The person's home: the login environment's `HOME`, else this user's ([`crate::home_dir`]).
/// `None` where there's none, or where the one that names it isn't an absolute path, which the
/// log says: never another home in its place.
pub fn home(login: &[(OsString, OsString)]) -> Option<PathBuf> {
    let Some(home) = var(login, "HOME").filter(|home| !home.is_empty()) else {
        return (crate::home_dir())
            .inspect_err(|refused| log::warn!("no home to look for harnesses in: {refused}"))
            .ok()
            .flatten();
    };
    let home = PathBuf::from(home);
    if home.is_absolute() {
        return Some(home);
    }
    log::warn!(
        "no home to look for harnesses in: the login environment's HOME, {}, isn't an absolute path",
        home.display()
    );
    None
}

/// The folders of the login `PATH`, in order.
pub fn path_dirs(login: &[(OsString, OsString)]) -> impl Iterator<Item = PathBuf> + '_ {
    var(login, "PATH")
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| !dir.as_os_str().is_empty())
}

/// Whether `path` is a file, through its links, that someone may run.
fn runs(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests;
