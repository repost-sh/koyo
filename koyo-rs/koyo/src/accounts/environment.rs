//! Claude Code's variables as the Claude Codes on the Mac see them: the login shell's
//! (`crate::login_shell`), since an app started from the Dock has none of the shell's.
//! `CLAUDE_CONFIG_DIR` and `CLAUDE_SECURESTORAGE_CONFIG_DIR` move the login (`docs/claude-accounts.md` 2), and a few
//! others make Claude Code ignore the login altogether (study pitfall 42): those are named to the
//! person, never stripped. No value is logged.


use koyo_accounts::Vars;

use crate::blocking::Blocking;
use crate::login_shell;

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

/// What the login shell says of Claude Code's variables (`login_shell`), or failing that the
/// app's own environment.
pub fn read(may: Blocking<'_>) -> Shell {
    from(login_shell::environment(may))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::login_shell::parse;

    #[test]
    fn a_defined_empty_secure_store_is_kept_apart_from_an_unset_one() {
        let shell = from(&parse(
            b"PATH=/bin\0CLAUDE_SECURESTORAGE_CONFIG_DIR=\0USER=ana\0ANTHROPIC_API_KEY=\0",
        ));
        assert_eq!(shell.vars.securestorage_config_dir.as_deref(), Some(""));
        assert_eq!(shell.vars.claude_config_dir, None);
        assert_eq!(shell.vars.user.as_deref(), Some("ana"));
        assert_eq!(shell.overridden_by, None);
    }

    #[test]
    fn a_variable_that_overrides_the_login_is_named() {
        let shell = from(&parse(b"PATH=/bin\0ANTHROPIC_BASE_URL=http://proxy\0"));
        assert_eq!(shell.overridden_by, Some("ANTHROPIC_BASE_URL"));
    }
}
