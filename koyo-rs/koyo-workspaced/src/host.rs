//! The host's facts (`docs/remote.md` 6.5): what only the host knows of itself and a client on
//! another machine can't compute, read once as the service starts, but for git, which is read as
//! it's asked: Add Host, run again, installs it while the service runs (`docs/hosts.md` H13).

use std::path::{Path, PathBuf};

use koyo_daemon::service::{self, System};
use koyo_workspace_control::{Cloud, Facts, WorkspaceDir};

/// The host's name, home, shell and data folder, and whether its daemons wait for a login after
/// a restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    /// The machine's name, which its gateway names its device in the pool by, and which the
    /// service's sentences name it by.
    pub name: String,
    pub home: PathBuf,
    pub shell: PathBuf,
    pub data_dir: PathBuf,
    pub waits_for_login: bool,
}

impl Host {
    /// This user's, as the environment and the system say, for the service in `dir`: its own
    /// job says whether it was loaded with nobody at the screen. A job the service manager
    /// can't be asked about is taken for one that doesn't wait, and logged.
    pub fn read(dir: &WorkspaceDir) -> Result<Host, String> {
        let home = koyo_daemon::home_dir()
            .map_err(|refused| refused.to_string())?
            .ok_or("no home folder: set HOME")?;
        let shell = koyo_daemon::user_shell(std::env::var_os("SHELL"))
            .ok_or("no shell: SHELL is unset and the user database has none")?;
        let data_dir = koyo_daemon::data_dir().ok_or("no data folder: set KOYO_DATA_DIR")?;
        let waits_for_login = System::of_this_user()
            .and_then(|manager| service::in_background(&dir.daemon(), &manager))
            .inspect_err(|error| log::warn!("can't tell how this host's jobs run: {error}"))
            .unwrap_or(false);
        let name = rustix::system::uname().nodename().to_string_lossy().into_owned();
        Ok(Host {
            name,
            home,
            shell,
            data_dir,
            waits_for_login,
        })
    }

    /// The folder new worktrees go in unless the host was told another: `~/koyo/workspaces`.
    pub fn default_worktrees_dir(&self) -> PathBuf {
        self.home.join("koyo").join("workspaces")
    }

    /// The facts, with new worktrees going in `worktrees_dir`, or the default with none, git
    /// as the host has it now, and Cloud on it as `cloud` says.
    pub fn facts(&self, worktrees_dir: Option<&Path>, cloud: Cloud) -> Facts {
        Facts {
            home: self.home.clone(),
            shell: self.shell.clone(),
            data_dir: self.data_dir.clone(),
            worktrees_dir: worktrees_dir
                .map_or_else(|| self.default_worktrees_dir(), Path::to_owned),
            worktrees_dir_chosen: worktrees_dir.is_some(),
            waits_for_login: self.waits_for_login,
            git: koyo_git::version(),
            system: koyo_gateway_control::System::THIS,
            cloud,
        }
    }
}
