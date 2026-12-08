//! Claude Code's variables as the Claude Codes on the Mac see them: the login shell's, as
//! `koyo_daemon::login` reads it, since an app started from the Dock has none of the shell's.
//! `CLAUDE_CONFIG_DIR` and `CLAUDE_SECURESTORAGE_CONFIG_DIR` move the login
//! (`docs/claude-accounts.md` 2), and a few others make Claude Code ignore the login altogether
//! (study pitfall 42): those are named to the person, never stripped. No value is logged. It's
//! read once a process: the person's rc files run once.

use std::ffi::OsString;
use std::sync::OnceLock;

use koyo_accounts::Vars;

use crate::blocking::Blocking;

/// What makes Claude Code use something other than the Mac's login, in the order said.
const OVERRIDES: [&str; 4] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
];

/// What the login shell says.
#[derive(Clone)]
pub struct Shell {
    pub vars: Vars,
    /// The first variable set that makes Claude Code ignore the accounts.
    pub overridden_by: Option<&'static str>,
}

fn from(vars: &[(String, String)]) -> Shell {
    let get = |name: &str| {
        vars.iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    Shell {
        vars: Vars {
            claude_config_dir: get("CLAUDE_CONFIG_DIR"),
            securestorage_config_dir: get("CLAUDE_SECURESTORAGE_CONFIG_DIR"),
            user: get("USER"),
        },
        overridden_by: OVERRIDES
            .into_iter()
            .find(|name| get(name).is_some_and(|value| !value.is_empty())),
    }
}

/// The variables of `environment` that are text, each `(name, value)`.
fn texts(environment: impl IntoIterator<Item = (OsString, OsString)>) -> Vec<(String, String)> {
    (environment.into_iter())
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

/// The login shell's, or failing that the app's own; read the first time it's asked for.
pub fn read(_may: Blocking<'_>) -> Shell {
    static READ: OnceLock<Shell> = OnceLock::new();
    READ.get_or_init(|| {
        let shell = koyo_daemon::user_shell(std::env::var_os("SHELL"))
            .ok_or_else(|| "SHELL is unset and the user database has none".to_owned());
        let vars = shell
            .and_then(|shell| koyo_daemon::login::environment(&shell))
            .map_or_else(
                |error| {
                    log::warn!("the login shell's environment couldn't be read ({error}); using the app's");
                    std::env::vars().collect()
                },
                texts,
            );
        from(&vars)
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(vars: &[(&str, &str)]) -> Vec<(String, String)> {
        (vars.iter())
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_defined_empty_secure_store_is_kept_apart_from_an_unset_one() {
        let shell = from(&pairs(&[
            ("PATH", "/bin"),
            ("CLAUDE_SECURESTORAGE_CONFIG_DIR", ""),
            ("USER", "ana"),
            ("ANTHROPIC_API_KEY", ""),
        ]));
        assert_eq!(shell.vars.securestorage_config_dir.as_deref(), Some(""));
        assert_eq!(shell.vars.claude_config_dir, None);
        assert_eq!(shell.vars.user.as_deref(), Some("ana"));
        assert_eq!(shell.overridden_by, None);
    }

    #[test]
    fn a_variable_that_overrides_the_login_is_named() {
        let shell = from(&pairs(&[("PATH", "/bin"), ("ANTHROPIC_BASE_URL", "http://proxy")]));
        assert_eq!(shell.overridden_by, Some("ANTHROPIC_BASE_URL"));
    }
}
