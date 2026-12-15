//! Where Claude Code's files are, in one value: the home folder and Claude Code's environment
//! variables.
//!
//! claude-swap reads these from its own process (`Path.home()`, `os.environ`) and its tests
//! patch them; here they're handed in, so a test sets one root and nothing it runs can reach the
//! person's real login. The gateway builds the machine's with [`Env::system`]; tests build a
//! sandbox (`testing::Sandbox`), whose every write the guard (`guard.rs`) holds to the sandbox's
//! folder.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Claude Code's environment variables that decide where its files live, as the Claude Code
/// processes on the machine see them: the gateway passes its login environment's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vars {
    /// `CLAUDE_CONFIG_DIR`, unset or empty meaning the default profile.
    pub claude_config_dir: Option<String>,
}

impl Vars {
    /// Claude Code's variables in the login environment `login`, each as it is there.
    ///
    /// # Errors
    /// A `CLAUDE_CONFIG_DIR` set to a path that isn't absolute: each Claude Code finds that one
    /// from the folder it starts in, so it names no one folder to read.
    pub fn of_login(login: &[(OsString, OsString)]) -> crate::Result<Vars> {
        let var = |name: &str| {
            (login.iter())
                .find(|(key, _)| key == name)
                .and_then(|(_, value)| value.to_str())
                .map(str::to_owned)
        };
        let vars = Vars {
            claude_config_dir: var("CLAUDE_CONFIG_DIR"),
        };
        match vars.config_dir() {
            Some(dir) if !Path::new(dir).is_absolute() => Err(crate::AccountsError::Config(format!(
                "the login environment's CLAUDE_CONFIG_DIR, {dir}, isn't an absolute path"
            ))),
            _ => Ok(vars),
        }
    }

    /// `CLAUDE_CONFIG_DIR` when set and non-empty, as cswap's `os.environ.get(...)` truthiness.
    pub fn config_dir(&self) -> Option<&str> {
        self.claude_config_dir
            .as_deref()
            .filter(|dir| !dir.is_empty())
    }
}

#[derive(Clone)]
pub struct Env {
    /// The home folder, cswap's `Path.home()`.
    pub home: PathBuf,
    pub vars: Vars,
    /// Set for a sandbox: every write must land under it, and none under the real login.
    pub(crate) sandbox: Option<PathBuf>,
}

impl Env {
    /// The machine's: `$HOME` and the given variables.
    ///
    /// # Errors
    /// In this crate's own tests, always: they run on a sandbox, never on the real login. Out
    /// of them, a `$HOME` that isn't a folder.
    pub fn system(vars: Vars) -> crate::Result<Env> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .ok_or_else(|| crate::AccountsError::Config("$HOME isn't set to a folder".into()))?;
        if cfg!(test) {
            return Err(crate::AccountsError::Guarded(home));
        }
        Ok(Env {
            home,
            vars,
            sandbox: None,
        })
    }

    /// The sandbox's folder, for a sandboxed run.
    pub fn sandbox(&self) -> Option<&Path> {
        self.sandbox.as_deref()
    }
}
