//! What a process the terminal daemon or the agent host starts on this machine is given
//! (`docs/hosts.md` 5.2): the variables to set over the login environment it starts in, and the
//! account a Claude Code started so runs as, which what it says of its account follows. On a main
//! machine, the pool's account in use's token, or none where the machine's own login is that
//! account or there is no token to give (Tokens). On a host, Koyo's copies of the harnesses: their
//! programs first on the `PATH`, each copy's configuration folder by its own variable and its own
//! update off (`koyo_daemon::harnesses::Copies`), and the account in use's token always, as a
//! copy has no login of its own and a login the person has on the host is never looked at. The
//! gateway's process decides it as its main machine, the pool's records or the machine's own
//! login change (`koyo_accounts::pool::token_for_start`) and keeps it in
//! [`GatewayDir::start_environment`], readable by its user alone; the terminal daemon and the
//! agent host read it whenever they start one, and merge it as it is, knowing nothing of the
//! harnesses. No file is no variable: a machine whose gateway doesn't run is in no pool, and its
//! own login serves.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::io;

use koyo_daemon::harnesses::Copies;
use serde::{Deserialize, Serialize};

use crate::kept;
use crate::paths::GatewayDir;

/// The variable Claude Code takes a token by.
const TOKEN: &str = "CLAUDE_CODE_OAUTH_TOKEN";

/// What a process started now is given. Its `Debug` names the variables and never shows a
/// value.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartEnvironment {
    /// The variables to set, by name.
    vars: BTreeMap<String, String>,
    /// The Claude account a Claude Code started now runs as, `email/organization`: the account
    /// in use where it's given its token, else the machine's own login; none where that's
    /// signed in to none.
    account: Option<String>,
}

impl StartEnvironment {
    /// What a process started on a main machine is given with `token`, the account in use's, to
    /// give, or nothing; a Claude Code started so running as `account`.
    pub fn on_main(token: Option<&str>, account: Option<String>) -> StartEnvironment {
        let vars = token.map(|token| (TOKEN.to_owned(), token.to_owned()));
        StartEnvironment {
            vars: vars.into_iter().collect(),
            account,
        }
    }

    /// What a process started on a host is given over its login environment `login`: Koyo's
    /// `copies` as it runs them, and `token`, the account in use's, or nothing; a Claude Code
    /// started so running as `account`.
    pub fn on_host(
        copies: &Copies,
        login: &[(OsString, OsString)],
        token: Option<&str>,
        account: Option<String>,
    ) -> StartEnvironment {
        let mut given = StartEnvironment::on_main(token, account);
        let vars = (copies.given(login).into_iter())
            .map(|(name, value)| (name.to_owned(), value.to_string_lossy().into_owned()));
        given.vars.extend(vars);
        given
    }

    /// What the gateway of `dir` keeps now: nothing with no file, as with no gateway.
    ///
    /// # Errors
    /// The file's read, or that it doesn't read.
    pub fn read(dir: &GatewayDir) -> io::Result<StartEnvironment> {
        kept::load(&dir.start_environment())
    }

    /// Keeps it for the daemons of `dir`.
    ///
    /// # Errors
    /// The file's write.
    pub fn save(&self, dir: &GatewayDir) -> io::Result<()> {
        kept::save(&dir.start_environment(), self)
    }

    /// Each variable, `(name, value)`.
    pub fn vars(&self) -> impl Iterator<Item = (&str, &str)> {
        (self.vars.iter()).map(|(name, value)| (name.as_str(), value.as_str()))
    }
}

impl fmt::Debug for StartEnvironment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StartEnvironment")
            .field("vars", &self.vars.keys().collect::<Vec<_>>())
            .field("account", &self.account)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn it_reads_back_none_is_nothing_and_a_token_is_never_shown() {
        let root = std::env::temp_dir().join(format!("koyo-start-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let dir = GatewayDir::at(&root);
        assert_eq!(StartEnvironment::read(&dir).unwrap(), StartEnvironment::default());
        let given = StartEnvironment::on_main(Some("sk-ant-oat01-ana"), Some("ana/".to_owned()));
        given.save(&dir).unwrap();
        let read = StartEnvironment::read(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(read, given);
        assert_eq!(
            read.vars().collect::<Vec<_>>(),
            [("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-ana")]
        );
        assert!(!format!("{read:?}").contains("sk-ant"));
        assert_eq!(StartEnvironment::on_main(None, None).vars().count(), 0);
    }

    #[test]
    fn on_a_host_a_process_runs_koyos_copies_on_the_token() {
        let copies = Copies::in_data(Path::new("/d"));
        let login: Vec<(OsString, OsString)> = vec![
            ("HOME".into(), "/home/ana".into()),
            ("PATH".into(), "/usr/bin:/bin".into()),
        ];
        let given = StartEnvironment::on_host(&copies, &login, Some("sk-ant-oat01-ana"), None);
        assert_eq!(
            given.vars().collect::<Vec<_>>(),
            [
                ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-ana"),
                ("CLAUDE_CONFIG_DIR", "/d/harnesses/.claude"),
                ("DISABLE_AUTOUPDATER", "1"),
                ("OPENCODE_CONFIG_DIR", "/d/harnesses/.config/opencode"),
                ("OPENCODE_DB", "/d/harnesses/.local/share/opencode/opencode.db"),
                ("OPENCODE_DISABLE_AUTOUPDATE", "1"),
                ("PATH", "/d/harnesses/.local/bin:/d/harnesses/.opencode/bin:/usr/bin:/bin"),
            ]
        );
        let tokenless = StartEnvironment::on_host(&copies, &login, None, None);
        assert!(tokenless.vars().all(|(name, _)| name != "CLAUDE_CODE_OAUTH_TOKEN"));
        assert_eq!(tokenless.vars().count(), 6);
    }
}
