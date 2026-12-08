//! Each harness's own installer, as its documentation gives it, and whether it takes a version:
//! Claude Code's `curl -fsSL https://claude.ai/install.sh | bash -s <version>`; `OpenCode`'s
//! `curl -fsSL https://opencode.ai/v2/install | bash -s -- --version <version>`, the installer of
//! its 2 releases; Gemini's `npm install -g @google/gemini-cli@<version>`, with npm's own syntax
//! for a version. Antigravity's `curl -fsSL https://antigravity.google/cli/install.sh | bash`
//! takes none: it installs the latest, and does nothing where `agy` is already.

use super::Harness;

/// How a harness's installer installs a version of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installer {
    /// A script fetched from `url` and run by `bash -s`, given `args`.
    Script {
        url: &'static str,
        args: Vec<String>,
    },
    /// `npm install -g <package>`.
    Npm { package: String },
}

impl Harness {
    /// Its own installer, installing `version`; `None` for one that can't be given a version.
    pub fn installer(self, version: &str) -> Option<Installer> {
        match self {
            Harness::Claude => Some(Installer::Script {
                url: "https://claude.ai/install.sh",
                args: vec![version.to_owned()],
            }),
            Harness::Opencode => Some(Installer::Script {
                url: "https://opencode.ai/v2/install",
                args: vec!["--".to_owned(), "--version".to_owned(), version.to_owned()],
            }),
            Harness::Gemini => Some(Installer::Npm {
                package: format!("@google/gemini-cli@{version}"),
            }),
            Harness::Antigravity => None,
        }
    }

    /// The programs its installer runs, which the login `PATH` must have: `curl` and `bash` for
    /// a script, and `tar`, which `OpenCode`'s unpacks its download with; `npm` for Gemini.
    pub fn needs(self) -> &'static [&'static str] {
        match self {
            Harness::Claude | Harness::Antigravity => &["curl", "bash"],
            Harness::Opencode => &["curl", "bash", "tar"],
            Harness::Gemini => &["npm"],
        }
    }
}
