//! Each harness's own installer, as its documentation gives it, which a host runs to put Koyo's
//! copy of it at its main machine's version: Claude Code's
//! `curl -fsSL https://claude.ai/install.sh | bash -s <version>`; `OpenCode`'s
//! `curl -fsSL https://opencode.ai/v2/install | bash -s -- --version <version>`, the installer of
//! its 2 releases. The other two are never put on a host ([`NotOnHosts`]): Antigravity's
//! `curl -fsSL https://antigravity.google/cli/install.sh | bash` takes no version, it installs the
//! latest; and Gemini CLI updates itself, as its settings alone can stop it doing, with no
//! variable a process can be given, so a copy of it would leave its main machine's version, and
//! update with the person's own npm.

use super::Harness;

/// A harness's installer, installing a version of it: a script fetched from `url` and run by
/// `bash -s`, given `args`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installer {
    pub url: &'static str,
    pub args: Vec<String>,
}

/// Why Koyo never puts a harness on a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOnHosts {
    /// Its installer installs only its latest version, never one named.
    NoVersion,
    /// Nothing a process can be given keeps it from updating itself.
    UpdatesItself,
}

impl Harness {
    /// Its own installer, installing `version`; why it's never put on a host instead.
    pub fn installer(self, version: &str) -> Result<Installer, NotOnHosts> {
        match self {
            Harness::Claude => Ok(Installer {
                url: "https://claude.ai/install.sh",
                args: vec![version.to_owned()],
            }),
            Harness::Opencode => Ok(Installer {
                url: "https://opencode.ai/v2/install",
                args: vec!["--".to_owned(), "--version".to_owned(), version.to_owned()],
            }),
            Harness::Antigravity => Err(NotOnHosts::NoVersion),
            Harness::Gemini => Err(NotOnHosts::UpdatesItself),
        }
    }

    /// The programs its installer runs, which the login `PATH` must have: `curl` and `bash`, and
    /// `tar`, which `OpenCode`'s unpacks its download with; none for one never installed.
    pub fn needs(self) -> &'static [&'static str] {
        match self {
            Harness::Claude => &["curl", "bash"],
            Harness::Opencode => &["curl", "bash", "tar"],
            Harness::Antigravity | Harness::Gemini => &[],
        }
    }
}
