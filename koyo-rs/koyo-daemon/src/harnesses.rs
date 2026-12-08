//! The harnesses on a machine: the agents' command lines Koyo starts (`docs/hosts.md` 5.2),
//! Claude Code, Antigravity, Gemini and `OpenCode`, each found and its version read by one rule,
//! here, which the gateway, as it records and installs them, and the agent host, as it starts
//! them, both follow. The gateway calls it; the agent host runs `koyo harnesses`
//! (`koyo_host::Command::Harnesses`), which prints what it finds and where it looked
//! ([`Lookup`]). The app names each, and shows its icon, by the same [`Harness`].
//!
//! On a host a harness is Koyo's own copy and nothing else ([`Copies`]). On a main machine
//! ([`Role`]) it is where Koyo's setting for it says, in what the agent host's folder says the
//! machine runs (`crate::agent_host::machine_file`), when that's a program; else the first
//! program of its name on the login `PATH` ([`crate::login`]); else where its own installer puts
//! it under the home. Its version is the first `x.y.z` its `--version` prints (`version`), read
//! again whenever its file changes, a copy's run as a process started on the host is. Its own
//! installer, and what that needs, is `installer`; what a device records of each harness it has,
//! and of bringing a host's copy to its main machine's version, `record`.

mod copies;
mod installer;
pub mod record;
mod version;

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use koyo_agent_wire::protocol::methods::Machine;
use serde::{Deserialize, Serialize};

use crate::agent_host;

pub use copies::{Copies, Role};
pub use installer::{Installer, NotOnHosts};
pub use version::{Stamp, Versions, version_in};

/// A harness Koyo runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Harness {
    Claude,
    Antigravity,
    Gemini,
    Opencode,
}

impl Harness {
    pub const ALL: [Harness; 4] = [
        Harness::Claude,
        Harness::Antigravity,
        Harness::Gemini,
        Harness::Opencode,
    ];

    /// Its word, which the agent host names its provider by and a record its name ends with.
    pub const fn word(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Antigravity => "antigravity",
            Harness::Gemini => "gemini",
            Harness::Opencode => "opencode",
        }
    }

    /// Its program's name.
    pub fn program(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Antigravity => "agy",
            Harness::Gemini => "gemini",
            Harness::Opencode => "opencode",
        }
    }

    /// What it's called wherever Koyo names it.
    pub const fn name(self) -> &'static str {
        match self {
            Harness::Claude => "Claude Code",
            Harness::Antigravity => "Google Antigravity",
            Harness::Gemini => "Gemini CLI",
            Harness::Opencode => "OpenCode",
        }
    }

    /// Koyo's setting of its path in what the machine runs, `machine`; none where it's unset.
    fn setting(self, machine: &Machine) -> Option<PathBuf> {
        let setting = match self {
            Harness::Claude => &machine.claude_path,
            Harness::Antigravity => &machine.antigravity_path,
            Harness::Gemini => &machine.gemini_path,
            Harness::Opencode => &machine.opencode_path,
        };
        (setting.as_deref())
            .filter(|setting| !setting.is_empty())
            .map(PathBuf::from)
    }

    /// Where its own installer puts it under the home, in the order looked in: Claude Code's
    /// `install.sh` and its older local install, `OpenCode`'s `install` and Antigravity's
    /// `install.sh`. Gemini's is npm, which puts it in npm's own folder, on the `PATH` wherever npm
    /// is.
    fn places(self) -> &'static [&'static str] {
        match self {
            Harness::Claude => &[".local/bin/claude", ".claude/local/claude"],
            Harness::Antigravity => &[".local/bin/agy"],
            Harness::Gemini => &[],
            Harness::Opencode => &[".opencode/bin/opencode"],
        }
    }

    /// Where it may be, in the order it's looked for: `setting`, the login `PATH` of `login`,
    /// then where its own installer puts it under `login`'s home.
    pub fn candidates(self, setting: Option<&Path>, login: &[(OsString, OsString)]) -> Vec<PathBuf> {
        let home = home(login);
        let installed = self.places().iter().map(|place| home.join(place));
        let mut candidates: Vec<PathBuf> = Vec::new();
        let on_path = path_dirs(login).map(|dir| dir.join(self.program()));
        for candidate in setting.map(Path::to_owned).into_iter().chain(on_path).chain(installed) {
            if !candidates.contains(&candidate) {
                candidates.push(candidate);
            }
        }
        candidates
    }

    /// Where it may be on the machine of the data folder `data`, which is `role` to the harnesses,
    /// its login environment `login`, in the order it's looked for: on a host, Koyo's copy alone;
    /// on a main machine, Koyo's setting in that folder first.
    pub fn sought(self, data: &Path, role: Role, login: &[(OsString, OsString)]) -> Vec<PathBuf> {
        match role {
            Role::Main => self.candidates(self.setting_in(data).as_deref(), login),
            Role::Host => Copies::in_data(data).program(self).into_iter().collect(),
        }
    }

    /// Where it is on the machine of the data folder `data`, which is `role` to the harnesses,
    /// its login environment `login`: the first of the places it's sought that's a program.
    pub fn find(self, data: &Path, role: Role, login: &[(OsString, OsString)]) -> Option<PathBuf> {
        let found = (self.sought(data, role, login).into_iter()).find(|path| runs(path));
        let setting = match role {
            Role::Main => self.setting_in(data),
            Role::Host => None,
        };
        if let Some(setting) = setting.filter(|setting| found.as_ref() != Some(setting)) {
            log::warn!(
                "Koyo's {self} path {} isn't a program; looking where its installer puts it",
                setting.display()
            );
        }
        found
    }

    /// Where it is on the machine of the data folder `data`, which is `role` to the harnesses,
    /// its login environment `login`, and its version as `versions` keeps it; with where it was
    /// looked for.
    pub fn look(
        self,
        data: &Path,
        role: Role,
        login: &[(OsString, OsString)],
        versions: &mut Versions,
    ) -> Lookup {
        Lookup {
            found: self.found(data, role, login, versions),
            sought: self.sought(data, role, login),
        }
    }

    /// Where it is and its version, as `versions` keeps it: a copy's read as a process started
    /// on the host runs it.
    pub fn found(
        self,
        data: &Path,
        role: Role,
        login: &[(OsString, OsString)],
        versions: &mut Versions,
    ) -> Option<Found> {
        let executable = self.find(data, role, login)?;
        let version = match role {
            Role::Main => versions.of(&executable, login),
            Role::Host => versions.of(&executable, &Copies::in_data(data).environment(login)),
        };
        Some(Found {
            executable,
            version,
        })
    }

    /// Koyo's setting of its path, as what the data folder `data`'s agent host says the machine
    /// runs; none with no file, or one that doesn't read, which is logged.
    fn setting_in(self, data: &Path) -> Option<PathBuf> {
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
        self.setting(&machine)
    }
}

impl fmt::Display for Harness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Harness {
    type Err = String;

    /// The harness of `word`, as [`Harness::word`] says it.
    fn from_str(word: &str) -> Result<Harness, String> {
        (Harness::ALL.into_iter())
            .find(|harness| harness.word() == word)
            .ok_or_else(|| format!("{word} isn't a harness Koyo runs"))
    }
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

/// The person's home: the login environment's `HOME`, else this user's.
pub fn home(login: &[(OsString, OsString)]) -> PathBuf {
    var(login, "HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .unwrap_or_default()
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
