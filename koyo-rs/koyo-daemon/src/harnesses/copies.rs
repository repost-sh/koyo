//! Koyo's own copies of the harnesses on a host (`docs/hosts.md` 5.2): what a machine is to its
//! harnesses ([`Role`]), and where a host keeps its copies ([`Copies`]), in `<data>/harnesses/`,
//! apart from anything the person has there. That folder is the home each copy's installer runs
//! in, so all it writes lands there, and each copy runs with the person's own home but its own
//! configuration folder under it, named by the harness's own variable, and its own update off.
//!
//! Claude Code's copy is `.local/bin/claude`, where its `install.sh` puts it, with its
//! configuration in `.claude` (`CLAUDE_CONFIG_DIR`, which moves `.claude.json` with it) and
//! `DISABLE_AUTOUPDATER=1`. `OpenCode`'s is `.opencode/bin/opencode`, where its installer puts
//! it, with its configuration in `.config/opencode` (`OPENCODE_CONFIG_DIR`, which takes the place
//! of its global configuration folder), its database, where its sign-ins and sessions are, in
//! `.local/share/opencode` (`OPENCODE_DB`), and `OPENCODE_DISABLE_AUTOUPDATE=1`. Its logs, state,
//! cache and repositories move only with the `XDG_*` folders every program shares, which no
//! process is given, so they stay in the person's.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::Harness;

/// What a machine is to the harnesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A main machine: the person keeps and runs their own harnesses there, and Koyo installs
    /// and changes nothing.
    Main,
    /// A host: it runs Koyo's copies of its main machine's harnesses alone.
    Host,
}

impl Harness {
    /// The harnesses a host keeps Koyo's copies of; the others are never put on one
    /// ([`super::NotOnHosts`]).
    pub const ON_HOSTS: [Harness; 2] = [Harness::Claude, Harness::Opencode];
}

/// Where a host keeps Koyo's copies of the harnesses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copies {
    root: PathBuf,
}

impl Copies {
    /// The copies of the data folder `data`, in its `harnesses`.
    pub fn in_data(data: &Path) -> Copies {
        Copies {
            root: data.join("harnesses"),
        }
    }

    /// The folder, the home their installers run in.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where `harness`'s copy is, its installer's place in the folder; `None` for one that's
    /// never put on a host.
    pub fn program(&self, harness: Harness) -> Option<PathBuf> {
        let place = match harness {
            Harness::Claude => ".local/bin/claude",
            Harness::Opencode => ".opencode/bin/opencode",
            Harness::Antigravity | Harness::Gemini => return None,
        };
        Some(self.root.join(place))
    }

    /// The folders of the copies' programs, which a process started on a host has first on its
    /// `PATH`.
    pub fn programs_on_path(&self) -> Vec<PathBuf> {
        (Harness::ON_HOSTS.into_iter())
            .filter_map(|harness| Some(self.program(harness)?.parent()?.to_owned()))
            .collect()
    }

    /// What `harness`'s copy takes the place of: the programs its installer put in the folder,
    /// which go when its main machine no longer has it. Its configuration folder, where its
    /// conversations are, stays.
    pub fn programs(&self, harness: Harness) -> Vec<PathBuf> {
        let places: &[&str] = match harness {
            Harness::Claude => &[".local/bin/claude", ".local/share/claude"],
            Harness::Opencode => &[".opencode/bin"],
            Harness::Antigravity | Harness::Gemini => &[],
        };
        places.iter().map(|place| self.root.join(place)).collect()
    }

    /// The variables `harness`'s copy is run with: its configuration folder by its own
    /// variable, and its own update off.
    pub fn vars(&self, harness: Harness) -> Vec<(&'static str, OsString)> {
        let folder = |place: &str| self.root.join(place).into_os_string();
        match harness {
            Harness::Claude => vec![
                ("CLAUDE_CONFIG_DIR", folder(".claude")),
                ("DISABLE_AUTOUPDATER", "1".into()),
            ],
            Harness::Opencode => vec![
                ("OPENCODE_CONFIG_DIR", folder(".config/opencode")),
                ("OPENCODE_DB", folder(".local/share/opencode/opencode.db")),
                ("OPENCODE_DISABLE_AUTOUPDATE", "1".into()),
            ],
            Harness::Antigravity | Harness::Gemini => Vec::new(),
        }
    }

    /// What a process started on the host is given over the login environment `login`: the
    /// copies' programs first on the `PATH`, and each copy's variables.
    pub fn given(&self, login: &[(OsString, OsString)]) -> Vec<(&'static str, OsString)> {
        let login_path = super::path_dirs(login);
        let path = std::env::join_paths(self.programs_on_path().into_iter().chain(login_path))
            .unwrap_or_default();
        std::iter::once(("PATH", path)).chain(self.vars_of_all()).collect()
    }

    /// The login environment `login` as a process started on the host has it, what it's given
    /// set over it.
    pub fn environment(&self, login: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
        over(login, self.given(login))
    }

    /// The environment a copy's installer runs in: the host's, `login` with what it's given over
    /// it, its home the folder, and none of the folders every program shares (`XDG_*`), which
    /// would lead what it writes out of the folder. Its programs are found on the login `PATH`.
    pub fn installing(&self, login: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
        let mut vars = self.vars_of_all();
        vars.push(("HOME", self.root.clone().into_os_string()));
        let mut environment = over(login, vars);
        environment.retain(|(name, _)| !name.to_string_lossy().starts_with("XDG_"));
        environment
    }

    /// Every copy's variables.
    fn vars_of_all(&self) -> Vec<(&'static str, OsString)> {
        (Harness::ON_HOSTS.into_iter())
            .flat_map(|harness| self.vars(harness))
            .collect()
    }
}

/// `login` with each of `vars` set over it, in place of what it had.
fn over(
    login: &[(OsString, OsString)],
    vars: Vec<(&'static str, OsString)>,
) -> Vec<(OsString, OsString)> {
    let mut environment: Vec<(OsString, OsString)> = (login.iter())
        .filter(|(name, _)| !vars.iter().any(|(set, _)| name == set))
        .cloned()
        .collect();
    environment.extend(vars.into_iter().map(|(name, value)| (name.into(), value)));
    environment
}
