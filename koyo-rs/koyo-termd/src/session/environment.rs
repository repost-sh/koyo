//! What a terminal's program is given: Koyo's own variables wherever it runs
//! (`docs/terminals.md` 5.3), and here, what it inherits of the login shell's environment, and
//! the shell integration for this machine's shells.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use koyo_term_control::Account;

use super::integration::{self, BashVersion, Injection};
use super::pty::Start;
use crate::host::Host;

/// Whether a program gets `key` of the login shell's environment, or of the daemon's when that
/// couldn't be read: what macOS gives an app started from the Dock or the Finder, and the
/// locale, and none of the rest. The daemon runs with the environment of whatever started it,
/// an app run from a shell or an agent's `koyo mcp`, and what they set (an agent's session
/// markers, a build's variables) isn't the terminal's.
pub(super) fn inherits(key: &str) -> bool {
    const KEPT: [&str; 10] = [
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "PATH",
        "TMPDIR",
        "LANG",
        "SSH_AUTH_SOCK",
        "COMMAND_MODE",
        "__CF_USER_TEXT_ENCODING",
    ];
    KEPT.contains(&key) || key.starts_with("LC_")
}

/// Where a program finds Koyo's terminal resources, as paths where it runs: the folder of
/// Ghostty's terminfo, for `TERM`, and the folder of its shell integration.
pub(super) struct Resources {
    pub terminfo: Option<String>,
    pub integration: Option<PathBuf>,
}

impl Resources {
    /// This machine's, which the engine writes once per version under its cache folder; none
    /// where it couldn't, which is logged for the terminfo.
    fn here() -> Resources {
        let terminfo = match koyo_term_engine::terminfo_dir() {
            Ok(dir) => Some(dir.to_string_lossy().into_owned()),
            Err(error) => {
                log::warn!(
                    "no terminfo for {}: {error}; children get xterm-256color",
                    koyo_term_engine::TERM
                );
                None
            }
        };
        let integration = koyo_term_engine::shell_integration_dir().ok();
        Resources {
            terminfo,
            integration,
        }
    }
}

/// What the program gets of Koyo's wherever it runs: `resources`, with `TERM` Ghostty's own
/// where its terminfo is and `xterm-256color` otherwise, and what identifies the terminal.
/// `COLORFGBG` says whether the app's theme is `dark`, once it's known. `FORCE_HYPERLINK` says
/// the terminal opens the links a program makes of its text (OSC 8), which programs that don't
/// know `TERM_PROGRAM=Koyo` otherwise print as plain text: Claude Code's `[Image #1]` among
/// them, a link to the picture only where links are said to work. Node's
/// `supports-hyperlinks` takes it before asking whether its output is a terminal, so such a
/// program writes links into a pipe or a file too: the price until they know Koyo. Then
/// `copies`, what a host gives a program of Koyo's copies; what the gateway gives it of the
/// pool's account in use ([`Host::start_environment`]), the account's token while the pool has
/// one in use, so a Claude Code started in the terminal runs as that account on every device,
/// unless the terminal was opened with the account withheld (`Account::Withheld`), as one that
/// signs in as another is; and what the terminal was opened with.
pub(super) fn koyo_environment(
    start: &Start<'_>,
    host: &Host,
    resources: &Resources,
    copies: impl IntoIterator<Item = (String, String)>,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = Vec::new();
    match &resources.terminfo {
        Some(dir) => {
            env.push(("TERM".into(), koyo_term_engine::TERM.into()));
            env.push(("TERMINFO".into(), dir.clone()));
        }
        None => env.push(("TERM".into(), "xterm-256color".into())),
    }
    if let Some(dir) = &resources.integration {
        env.push((
            "GHOSTTY_RESOURCES_DIR".into(),
            dir.to_string_lossy().into_owned(),
        ));
    }
    env.push(("COLORTERM".into(), "truecolor".into()));
    env.push(("FORCE_HYPERLINK".into(), "1".into()));
    if let Some(dark) = start.dark {
        let colors = if dark { "15;0" } else { "0;15" };
        env.push(("COLORFGBG".into(), colors.into()));
    }
    env.push(("TERM_PROGRAM".into(), "Koyo".into()));
    env.push((
        "TERM_PROGRAM_VERSION".into(),
        env!("CARGO_PKG_VERSION").into(),
    ));
    env.push(("KOYO_TERMINAL".into(), start.handle.as_str().to_owned()));
    if let Some(worktree) = start.worktree {
        env.push((
            "KOYO_WORKTREE".into(),
            worktree.path.to_string_lossy().into_owned(),
        ));
    }
    env.extend(copies);
    if start.account == Account::InUse {
        let given = host.start_environment();
        env.extend(given.vars().map(|(name, value)| (name.to_owned(), value.to_owned())));
    }
    for (key, value) in start.env {
        env.push((key.clone(), value.clone()));
    }
    env
}

/// What the program gets here over `base`, what it inherits ([`inherits`]): Koyo's own
/// ([`koyo_environment`]) with this machine's resources, and the shell integration for `argv`,
/// with the argv it needs when it needs another. On a host, its copies are what its file gives
/// a program started now of Koyo's copies ([`Host::as_host`]): their folder first on `base`'s
/// `PATH`, and each copy's variables, so a `claude` typed there runs Koyo's copy in its own
/// folders, whether the gateway runs or not.
pub(super) fn here(
    start: &Start<'_>,
    argv: &[String],
    base: &[(OsString, OsString)],
    host: &Host,
) -> (Vec<(String, String)>, Injection) {
    let resources = Resources::here();
    let lossy = |text: OsString| text.to_string_lossy().into_owned();
    let copies = (host.as_host().into_iter())
        .flat_map(|as_host| as_host.given.set_over(base))
        .map(|(name, value)| (lossy(name), lossy(value)));
    let mut env = koyo_environment(start, host, &resources, copies);
    let Some(dir) = &resources.integration else {
        return (env, Injection::default());
    };
    let get = |key: &str| {
        (start.env.get(key).cloned()).or_else(|| {
            let (_, value) = base.iter().find(|(name, _)| name == key)?;
            value.to_str().map(str::to_owned)
        })
    };
    let runs = |program: &str, script: &Path| runs_here(host, program, script);
    let mut injection = integration::inject(argv, dir, get, runs);
    env.append(&mut injection.env);
    (env, injection)
}

/// Whether the bash at `program` here runs Ghostty's script at `script`: it is 4.4 or later,
/// asked of it once, and the script is there, which is logged when it isn't.
fn runs_here(host: &Host, program: &str, script: &Path) -> bool {
    if !(host.bash_version(Path::new(program))).is_some_and(BashVersion::integrates) {
        return false;
    }
    let there = script.is_file();
    if !there {
        log::warn!("no bash integration at {}", script.display());
    }
    there
}
