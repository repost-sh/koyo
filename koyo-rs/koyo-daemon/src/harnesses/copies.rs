//! Koyo's own copies of the harnesses on a host (`docs/hosts.md` 5.2): how each harness Koyo
//! puts on a host is kept there, one [`HostCopy`] each ([`copy`]), and where a host
//! keeps them ([`Copies`]), in `<data>/harnesses/`, apart from anything the person has there.
//! That folder is the home each copy's installer runs in, so all it writes lands there, and each
//! copy runs with the person's own home but its own configuration folder under it, named by the
//! harness's own variable, and its own update off.
//!
//! Each part is as the harness's own documentation gives it. Claude Code's installer is
//! `curl -fsSL https://claude.ai/install.sh | bash -s <version>`, which puts it in
//! `.local/bin/claude`; it runs with its configuration in `.claude` (`CLAUDE_CONFIG_DIR`, which
//! moves `.claude.json` with it) and `DISABLE_AUTOUPDATER=1`. `OpenCode`'s is
//! `curl -fsSL https://opencode.ai/v2/install | bash -s -- --version <version>`, the installer of
//! its 2 releases, which puts it in `.opencode/bin/opencode`, unpacking its download with `tar`;
//! it runs with its configuration in `.config/opencode` (`OPENCODE_CONFIG_DIR`, which takes the
//! place of its global configuration folder), its database, where its sign-ins and sessions are,
//! in `.local/share/opencode` (`OPENCODE_DB`), and `OPENCODE_DISABLE_AUTOUPDATE=1`. Its logs,
//! state, cache and repositories move only with the `XDG_*` folders every program shares, which
//! no process is given, so they stay in the person's.
//!
//! The others are never put on a host ([`NotOnHosts`]): Antigravity's
//! `curl -fsSL https://antigravity.google/cli/install.sh | bash` takes no version, it installs the
//! latest; `SpaceXSI`'s `curl -fsSL https://x.ai/cli/unified/install.sh | bash` is the same shape;
//! and Gemini CLI updates itself, as its settings alone can stop it doing, with no
//! variable a process can be given, so a copy of it would leave its main machine's version, and
//! update with the person's own npm.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use koyo_chat_api::harness::Harness;

use super::places;

/// What a machine is to the harnesses, which says where one is found and the environment a
/// harness found there runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role<'a> {
    /// A main machine: the person keeps and runs their own harnesses there, in its login
    /// environment, and Koyo installs and changes nothing.
    Main,
    /// A host: it runs Koyo's copies of its main machine's harnesses alone, in `environment`,
    /// the login environment with what a process started there is given of the copies
    /// ([`CopiesGiven::over`]).
    Host {
        environment: &'a [(OsString, OsString)],
    },
}

/// How Koyo keeps a copy of a harness on a host.
#[derive(Debug, PartialEq, Eq)]
pub struct HostCopy {
    /// Its installer: a script fetched from `url` and run by `bash -s`, given `args`, then the
    /// version.
    url: &'static str,
    args: &'static [&'static str],
    /// The programs its installer runs, which the host's login `PATH` must have.
    pub needs: &'static [&'static str],
    /// Where its installer puts its program in the folder: the first of [`super::places`].
    program: &'static str,
    /// What it takes the place of in the folder, its program among them, which goes when its
    /// main machine no longer has it. Its configuration folder, where its conversations are,
    /// stays.
    programs: &'static [&'static str],
    /// The variables it runs with: its configuration folder by its own variable, and its own
    /// update off.
    vars: &'static [(&'static str, Set)],
}

/// What a copy's variable is set to.
#[derive(Debug, PartialEq, Eq)]
enum Set {
    /// This place in the folder.
    In(&'static str),
    /// This value.
    To(&'static str),
}

static CLAUDE: HostCopy = HostCopy {
    url: "https://claude.ai/install.sh",
    args: &[],
    needs: &["curl", "bash"],
    program: places(Harness::Claude)[0],
    programs: &[".local/bin/claude", ".local/share/claude"],
    vars: &[
        ("CLAUDE_CONFIG_DIR", Set::In(".claude")),
        ("DISABLE_AUTOUPDATER", Set::To("1")),
    ],
};

static OPENCODE: HostCopy = HostCopy {
    url: "https://opencode.ai/v2/install",
    args: &["--", "--version"],
    needs: &["curl", "bash", "tar"],
    program: places(Harness::Opencode)[0],
    programs: &[".opencode/bin"],
    vars: &[
        ("OPENCODE_CONFIG_DIR", Set::In(".config/opencode")),
        ("OPENCODE_DB", Set::In(".local/share/opencode/opencode.db")),
        ("OPENCODE_DISABLE_AUTOUPDATE", Set::To("1")),
    ],
};

/// Why Koyo never puts a harness on a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOnHosts {
    /// Its installer installs only its latest version, never one named.
    NoVersion,
    /// Nothing a process can be given keeps it from updating itself.
    UpdatesItself,
}

/// A harness's installer, installing a version of it: a script fetched from `url` and run by
/// `bash -s`, given `args`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installer {
    pub url: &'static str,
    pub args: Vec<String>,
}

/// How Koyo keeps a copy of `harness` on a host; why it's never put on one instead.
pub fn copy(harness: Harness) -> Result<&'static HostCopy, NotOnHosts> {
    match harness {
        Harness::Claude => Ok(&CLAUDE),
        Harness::Opencode => Ok(&OPENCODE),
        Harness::Antigravity | Harness::Grok => Err(NotOnHosts::NoVersion),
        Harness::Gemini => Err(NotOnHosts::UpdatesItself),
    }
}

/// The harnesses a host keeps Koyo's copies of: each that has a [`HostCopy`].
pub fn on_hosts() -> impl Iterator<Item = Harness> {
    (Harness::ALL.into_iter()).filter(|harness| copy(*harness).is_ok())
}

impl HostCopy {
    /// Its installer, installing `version`.
    pub fn installer(&self, version: &str) -> Installer {
        let args = self.args.iter().copied().chain([version]);
        Installer {
            url: self.url,
            args: args.map(str::to_owned).collect(),
        }
    }
}

/// What a process started on a host is given of Koyo's copies there: the folders of their
/// programs, put first on the `PATH` of the login environment it starts in, and each copy's
/// variables. It follows from the host following a main machine alone, so it holds whatever
/// account is in use and whether the gateway runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopiesGiven {
    /// The folders put first on the `PATH`, in order.
    pub path: Vec<PathBuf>,
    /// The variables set, by name.
    pub vars: BTreeMap<String, String>,
}

impl CopiesGiven {
    /// What's set over the login environment `login`: the `PATH`, its folders first and then
    /// the login's, and each variable.
    pub fn set_over(&self, login: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
        let path = std::env::join_paths(self.path.iter().cloned().chain(super::path_dirs(login)))
            .unwrap_or_default();
        let vars = (self.vars.iter()).map(|(name, value)| (name.into(), value.into()));
        std::iter::once(("PATH".into(), path)).chain(vars).collect()
    }

    /// The login environment `login` as a process started on the host has it, what it's given
    /// set over it.
    pub fn over(&self, login: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
        over(login, self.set_over(login))
    }
}

/// Where a host keeps Koyo's copies of the harnesses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copies {
    root: PathBuf,
}

impl Copies {
    /// The copies of the data folder `data`, in its `harnesses`.
    pub fn in_data(data: &Path) -> Copies {
        Copies::at(data.join("harnesses"))
    }

    /// Copies whose folder is `root`: a worktree's container's home, where its harnesses keep
    /// their configuration (`docs/cloud.md` 3.3).
    pub fn at(root: impl Into<PathBuf>) -> Copies {
        Copies { root: root.into() }
    }

    /// The folder, the home their installers run in.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where `harness`'s copy is; `None` for one that's never put on a host.
    pub fn program(&self, harness: Harness) -> Option<PathBuf> {
        let copy = copy(harness).ok()?;
        Some(self.root.join(copy.program))
    }

    /// What `copy` takes the place of in the folder, which goes when its main machine no longer
    /// has it.
    pub fn programs(&self, copy: &HostCopy) -> Vec<PathBuf> {
        (copy.programs.iter()).map(|place| self.root.join(place)).collect()
    }

    /// The variables `copy` is run with.
    fn vars(&self, copy: &HostCopy) -> Vec<(&'static str, OsString)> {
        let set = |set: &Set| match set {
            Set::In(place) => self.root.join(place).into_os_string(),
            Set::To(value) => OsString::from(value),
        };
        (copy.vars.iter()).map(|(name, value)| (*name, set(value))).collect()
    }

    /// The folders of the copies' programs, which a process started on a host has first on its
    /// `PATH`.
    fn programs_on_path(&self) -> Vec<PathBuf> {
        (on_hosts())
            .filter_map(|harness| Some(self.program(harness)?.parent()?.to_owned()))
            .collect()
    }

    /// What a process started on the host is given of the copies.
    pub fn given(&self) -> CopiesGiven {
        let vars = (self.vars_of_all().into_iter())
            .map(|(name, value)| (name.to_owned(), value.to_string_lossy().into_owned()));
        CopiesGiven {
            path: self.programs_on_path(),
            vars: vars.collect(),
        }
    }

    /// The environment a copy's installer runs in: the host's, `login` with what it's given over
    /// it, its home the folder, and none of the folders every program shares (`XDG_*`), which
    /// would lead what it writes out of the folder. Its programs are found on the login `PATH`.
    pub fn installing(&self, login: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
        let mut vars: Vec<(OsString, OsString)> = (self.vars_of_all().into_iter())
            .map(|(name, value)| (name.into(), value))
            .collect();
        vars.push(("HOME".into(), self.root.clone().into_os_string()));
        let mut environment = over(login, vars);
        environment.retain(|(name, _)| !name.to_string_lossy().starts_with("XDG_"));
        environment
    }

    /// Every copy's variables.
    fn vars_of_all(&self) -> Vec<(&'static str, OsString)> {
        (Harness::ALL.into_iter())
            .filter_map(|harness| copy(harness).ok())
            .flat_map(|copy| self.vars(copy))
            .collect()
    }
}

/// `login` with each of `vars` set over it, in place of what it had.
fn over(
    login: &[(OsString, OsString)],
    vars: Vec<(OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    let mut environment: Vec<(OsString, OsString)> = (login.iter())
        .filter(|(name, _)| !vars.iter().any(|(set, _)| name == set))
        .cloned()
        .collect();
    environment.extend(vars);
    environment
}
