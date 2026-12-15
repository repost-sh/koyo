//! Git that runs no program of the person's (`docs/hosts.md` 12), as every git command of a move
//! runs: the settings that keep their hooks and their file system monitor out, read once for each
//! operation on a repository, and each of its commands built with them, where the repository is.

use std::path::Path;

use koyo_place::Place;

use crate::command::{Git, Result};

/// The settings for the git commands of one operation on a repository, so that none runs a
/// program of the person's. Hooks are looked for where there are none (`core.hooksPath`); each
/// hook the config defines (`hook.<name>.command`), which git would run wherever hooks are looked
/// for, is turned off; and so is the file system monitor (`core.fsmonitor`), which git asks
/// whenever it reads the index. They go in each command's environment, where a hook's name needs
/// no quoting, so the programs git starts for the command take them too.
pub(crate) struct Hookless {
    /// Where the repository is, which its commands run in.
    place: Place,
    settings: Vec<(String, &'static str)>,
}

impl Hookless {
    /// The settings for an operation on the repository at `dir`, in `place`, from the hooks its
    /// config defines; an error when that can't be read.
    pub(crate) fn read(place: &Place, dir: &Path) -> Result<Hookless> {
        let defined = Git::at(place, dir)?
            .args([
                "config",
                "--name-only",
                "--get-regexp",
                r"^hook\..*\.command$",
            ])
            .find()?
            .unwrap_or_default();
        let names = defined
            .lines()
            .filter_map(|key| key.strip_prefix("hook.")?.strip_suffix(".command"));
        let settings = [("core.hooksPath", "/dev/null"), ("core.fsmonitor", "false")]
            .map(|(key, value)| (key.to_owned(), value))
            .into_iter()
            .chain(names.map(|name| (format!("hook.{name}.enabled"), "false")))
            .collect();
        Ok(Hookless {
            place: place.clone(),
            settings,
        })
    }

    /// Where the repository is.
    pub(crate) fn place(&self) -> &Place {
        &self.place
    }

    /// Git in `dir`, where the repository is, with these settings; an error where no git is
    /// installed ([`Git::at`]).
    pub(crate) fn git(&self, dir: &Path) -> Result<Git> {
        let git = (Git::at(&self.place, dir)?)
            .env("GIT_CONFIG_COUNT", self.settings.len().to_string());
        Ok((self.settings.iter())
            .enumerate()
            .fold(git, |git, (n, (key, value))| {
                git.env(&format!("GIT_CONFIG_KEY_{n}"), key)
                    .env(&format!("GIT_CONFIG_VALUE_{n}"), value)
            }))
    }
}
