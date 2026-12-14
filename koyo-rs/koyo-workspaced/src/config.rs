//! What the service is told on its command line, and the command that runs it.

use std::path::{Path, PathBuf};

use koyo_gateway_control::GatewayDir;
use koyo_workspace_control::WorkspaceDir;

pub const USAGE: &str = "usage: koyo-workspaced --terminals <socket> --agents <socket> \
--gateway <folder> [--incus <socket>] [--dir <folder>] [--foreground] | koyo-workspaced pipe \
<socket> <fetch> | koyo-workspaced watch [--recursive] <folder> [ARGS] | \
koyo-workspaced splice <name>";

/// The command that runs this program as the service: the program, and the words before the
/// service's own, as `koyo workspace` in the app and on a host, `koyo-workspaced` alone. The
/// service runs it again as the connection a fetch of a move's commits goes through
/// (`moves::pipe`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    pub program: PathBuf,
    pub words: Vec<String>,
}

impl Own {
    /// The folder Koyo is installed in: the one the program's own folder is in, as a Linux
    /// install's program is `<root>/current/koyo`, which a worktree's container is given
    /// read-only (`docs/cloud.md` 3.3).
    pub fn install(&self) -> Option<&Path> {
        self.program.parent()?.parent()
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub dir: WorkspaceDir,
    /// The socket the host's terminal daemon listens on when it runs.
    pub terminals: PathBuf,
    /// The socket the host's agent host listens on.
    pub agents: PathBuf,
    /// The folder of the host's gateway, which reaches the other hosts of its pool.
    pub gateway: GatewayDir,
    /// The socket Incus listens on, its own unless told another.
    pub incus: PathBuf,
    /// The command that runs this program as the service.
    pub own: Own,
    /// The release this service came with, written beside its socket with its build.
    pub release: String,
    /// Logs to stderr rather than the log file.
    pub foreground: bool,
}

impl Config {
    /// The configuration `args` give to the service `own` runs, the folder defaulting to the
    /// app's data folder plus `workspace`, and Incus's socket to its own
    /// ([`koyo_incus::SOCKET`]).
    pub fn from_args(
        release: &str,
        own: Own,
        args: impl IntoIterator<Item = String>,
    ) -> Result<Config, String> {
        let mut args = args.into_iter();
        let mut dir = None;
        let mut terminals = None;
        let mut agents = None;
        let mut gateway = None;
        let mut incus = None;
        let mut foreground = false;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--dir" => {
                    let value = args.next().ok_or("--dir needs a value")?;
                    dir = Some(WorkspaceDir::at(value));
                }
                "--terminals" => {
                    let value = args.next().ok_or("--terminals needs a value")?;
                    terminals = Some(PathBuf::from(value));
                }
                "--agents" => {
                    let value = args.next().ok_or("--agents needs a value")?;
                    agents = Some(PathBuf::from(value));
                }
                "--gateway" => {
                    let value = args.next().ok_or("--gateway needs a value")?;
                    gateway = Some(GatewayDir::at(value));
                }
                "--incus" => {
                    let value = args.next().ok_or("--incus needs a value")?;
                    incus = Some(PathBuf::from(value));
                }
                "--foreground" => foreground = true,
                other => return Err(format!("unknown argument {other}")),
            }
        }
        let dir = dir
            .or_else(WorkspaceDir::from_env)
            .ok_or("no data folder: set KOYO_DATA_DIR or pass --dir")?;
        let terminals = terminals.ok_or("no terminal daemon: pass --terminals")?;
        let agents = agents.ok_or("no agent host: pass --agents")?;
        let gateway = gateway.ok_or("no gateway: pass --gateway")?;
        Ok(Config {
            dir,
            terminals,
            agents,
            gateway,
            incus: incus.unwrap_or_else(|| PathBuf::from(koyo_incus::SOCKET)),
            own,
            release: release.to_owned(),
            foreground,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    fn own() -> Own {
        Own {
            program: "/bin/koyo".into(),
            words: vec!["workspace".into()],
        }
    }

    #[test]
    fn arguments_set_the_folder_the_terminals_the_agents_the_gateway_incus_and_the_foreground() {
        let words = ["--dir", "/data/workspace", "--terminals", "/data/term/daemon.sock"];
        let agents = ["--agents", "/data/agent/daemon.sock"];
        let gateway = ["--gateway", "/data/gateway", "--foreground"];
        let all = [&words[..], &agents, &gateway].concat();
        let config = Config::from_args("1.9", own(), args(&all)).unwrap();
        assert_eq!(config.dir.root(), Path::new("/data/workspace"));
        assert_eq!(config.terminals, Path::new("/data/term/daemon.sock"));
        assert_eq!(config.agents, Path::new("/data/agent/daemon.sock"));
        assert_eq!(config.gateway.root(), Path::new("/data/gateway"));
        assert!(config.foreground);
        assert_eq!(config.release, "1.9");
        assert_eq!(config.incus, Path::new("/var/lib/incus/unix.socket"));
        let told = [&all[..], &["--incus", "/run/incus.sock"]].concat();
        let config = Config::from_args("1.9", own(), args(&told)).unwrap();
        assert_eq!(config.incus, Path::new("/run/incus.sock"));
        assert!(Config::from_args("1.9", own(), args(&["--dir"])).is_err());
        assert!(Config::from_args("1.9", own(), args(&["--port", "1"])).is_err());
        let no_gateway = Config::from_args("1.9", own(), args(&[&words[..], &agents].concat()));
        assert!(no_gateway.is_err());
        let no_agents = Config::from_args("1.9", own(), args(&[&words[..], &gateway].concat()));
        assert!(no_agents.is_err());
    }
}
