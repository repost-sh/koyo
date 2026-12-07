//! What the service is told on its command line.

use std::path::PathBuf;

use koyo_workspace_control::WorkspaceDir;

pub const USAGE: &str =
    "usage: koyo-workspaced --terminals <socket> [--dir <folder>] [--foreground]";

#[derive(Clone, Debug)]
pub struct Config {
    pub dir: WorkspaceDir,
    /// The socket the host's terminal daemon listens on when it runs.
    pub terminals: PathBuf,
    /// The release this service came with, said in every welcome.
    pub release: String,
    /// Logs to stderr rather than the log file.
    pub foreground: bool,
}

impl Config {
    /// The configuration `args` give, the folder defaulting to the app's data folder plus
    /// `workspace`.
    pub fn from_args(
        release: &str,
        args: impl IntoIterator<Item = String>,
    ) -> Result<Config, String> {
        let mut args = args.into_iter();
        let mut dir = None;
        let mut terminals = None;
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
                "--foreground" => foreground = true,
                other => return Err(format!("unknown argument {other}")),
            }
        }
        let dir = dir
            .or_else(WorkspaceDir::from_env)
            .ok_or("no data folder: set KOYO_DATA_DIR or pass --dir")?;
        let terminals = terminals.ok_or("no terminal daemon: pass --terminals")?;
        Ok(Config {
            dir,
            terminals,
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

    #[test]
    fn arguments_set_the_folder_the_terminals_and_the_foreground() {
        let words = ["--dir", "/data/workspace", "--terminals", "/data/term/daemon.sock"];
        let config = Config::from_args("1.9", args(&[&words[..], &["--foreground"]].concat()));
        let config = config.unwrap();
        assert_eq!(config.dir.root(), Path::new("/data/workspace"));
        assert_eq!(config.terminals, Path::new("/data/term/daemon.sock"));
        assert!(config.foreground);
        assert_eq!(config.release, "1.9");
        assert!(Config::from_args("1.9", args(&["--dir"])).is_err());
        assert!(Config::from_args("1.9", args(&["--port", "1"])).is_err());
        let no_terminals = Config::from_args("1.9", args(&["--dir", "/data/workspace"]));
        assert!(no_terminals.is_err());
    }
}
