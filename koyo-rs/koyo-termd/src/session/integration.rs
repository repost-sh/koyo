//! Ghostty's shell integration, injected the way Ghostty injects it (its
//! `src/shell-integration/README.md`, and `src/termio/shell_integration.zig` at the commit the
//! engine pins, 83fb956), so the shell marks its prompts and commands (OSC 133) and reports its
//! folder (OSC 7), which the status follows (`docs/terminals.md` 5.7): zsh through `ZDOTDIR`,
//! fish through `XDG_DATA_DIRS`, bash by starting it in POSIX mode with `ENV` naming Ghostty's
//! script, which then reads the startup files bash would have read. That script needs bash 4.4
//! or later, so an older bash, as macOS's 3.2, is left alone, as is one where the script isn't:
//! the machine the bash runs on says, this one or a worktree's container.
//! `KOYO_SHELL_INTEGRATION=off` in a terminal's environment leaves its shell alone.

use std::path::Path;

/// A bash's version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BashVersion {
    pub major: u32,
    pub minor: u32,
}

impl BashVersion {
    /// The oldest bash Ghostty's script works in.
    const INTEGRATED: BashVersion = BashVersion { major: 4, minor: 4 };

    /// The version `bash --version` prints first: `GNU bash, version 5.2.15(1)-release`.
    pub fn parse(printed: &str) -> Option<BashVersion> {
        let first = printed.lines().next()?;
        let (_, after) = first.split_once("version ")?;
        let mut numbers = after.split(|c: char| !c.is_ascii_digit());
        let major = numbers.next()?.parse().ok()?;
        let minor = numbers.next()?.parse().ok()?;
        Some(BashVersion { major, minor })
    }

    /// Whether Ghostty's script works in it.
    pub fn integrates(self) -> bool {
        self >= BashVersion::INTEGRATED
    }
}

/// What starts a shell with the integration: the argv to run in place of the one asked, when
/// the integration needs other arguments, and the variables to add.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Injection {
    pub argv: Option<Vec<String>>,
    pub env: Vec<(String, String)>,
}

/// The injection for `argv`, the program about to run and its arguments (a login shell as
/// `[shell, "--login"]`), the scripts being under `resources` (Ghostty's
/// `GHOSTTY_RESOURCES_DIR`), as paths where it runs. `get` reads what the program's environment
/// holds otherwise, so the person's own `ZDOTDIR`, `XDG_DATA_DIRS`, `ENV` and `HISTFILE` are
/// kept; `bash_runs` says whether the bash at a path runs Ghostty's script at another, asked
/// only of a bash that would be given it.
pub fn inject(
    argv: &[String],
    resources: &Path,
    get: impl Fn(&str) -> Option<String>,
    bash_runs: impl FnOnce(&str, &Path) -> bool,
) -> Injection {
    let Some(program) = argv.first() else {
        return Injection::default();
    };
    if get("KOYO_SHELL_INTEGRATION").as_deref() == Some("off") {
        return Injection::default();
    }
    let scripts = resources.join("shell-integration");
    let name = (Path::new(program).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or(program)
        .trim_start_matches('-');
    let env = match name {
        "zsh" => {
            let zdotdir = scripts.join("zsh").to_string_lossy().into_owned();
            let mut env = vec![("ZDOTDIR".to_owned(), zdotdir)];
            if let Some(own) = get("ZDOTDIR") {
                env.push(("GHOSTTY_ZSH_ZDOTDIR".to_owned(), own));
            }
            env
        }
        "fish" => {
            let dir = scripts.to_string_lossy().into_owned();
            let rest = (get("XDG_DATA_DIRS").filter(|dirs| !dirs.is_empty()))
                .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
            vec![
                ("XDG_DATA_DIRS".to_owned(), format!("{dir}:{rest}")),
                ("GHOSTTY_SHELL_INTEGRATION_XDG_DIR".to_owned(), dir),
            ]
        }
        "bash" => return setup_bash(argv, &scripts, get, bash_runs).unwrap_or_default(),
        _ => Vec::new(),
    };
    Injection { argv: None, env }
}

/// Ghostty's `setupBash`: bash in POSIX mode, which reads no startup file but the one `ENV`
/// names, Ghostty's script, told in `GHOSTTY_BASH_INJECT` which of them it was asked not to
/// read, so it reads the rest as bash would have: the profile for a login shell (`--login`,
/// kept), the rc files otherwise. `None` for what Ghostty leaves alone: a bash that won't be
/// interactive (`-c`), one already asked for POSIX mode, and one that doesn't run the script
/// (`bash_runs`).
fn setup_bash(
    argv: &[String],
    scripts: &Path,
    get: impl Fn(&str) -> Option<String>,
    bash_runs: impl FnOnce(&str, &Path) -> bool,
) -> Option<Injection> {
    let (program, given) = argv.split_first()?;
    let mut posix = vec![program.clone(), "--posix".to_owned()];
    let mut flags = "1".to_owned();
    let mut rcfile = None;
    let mut given = given.iter();
    while let Some(arg) = given.next() {
        match arg.as_str() {
            "--posix" => return None,
            "--norc" => flags.push_str(" --norc"),
            "--noprofile" => flags.push_str(" --noprofile"),
            "--rcfile" | "--init-file" => rcfile = given.next().cloned(),
            "-" | "--" => {
                posix.push(arg.clone());
                posix.extend(given.by_ref().cloned());
            }
            short if short.len() > 1 && short.starts_with('-') && !short.starts_with("--") => {
                if short.contains('c') {
                    return None;
                }
                posix.push(arg.clone());
            }
            _ => posix.push(arg.clone()),
        }
    }
    let script = scripts.join("bash").join("ghostty.bash");
    if !bash_runs(program, &script) {
        return None;
    }
    let mut env = Vec::new();
    if let Some(own) = get("ENV") {
        env.push(("GHOSTTY_BASH_ENV".to_owned(), own));
    }
    env.push(("ENV".to_owned(), script.to_string_lossy().into_owned()));
    env.push(("GHOSTTY_BASH_INJECT".to_owned(), flags));
    if let Some(rcfile) = rcfile {
        env.push(("GHOSTTY_BASH_RCFILE".to_owned(), rcfile));
    }
    if get("HISTFILE").is_none()
        && let Some(home) = get("HOME")
    {
        env.push(("HISTFILE".to_owned(), format!("{home}/.bash_history")));
        env.push(("GHOSTTY_BASH_UNEXPORT_HISTFILE".to_owned(), "1".to_owned()));
    }
    Some(Injection {
        argv: Some(posix),
        env,
    })
}

#[cfg(test)]
mod tests;
