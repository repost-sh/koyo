//! `koyo container exec` (`docs/cloud.md` 3.3 and 5), which runs a program in the worktree
//! container its folder names from a process here, as ssh would: what a terminal here runs for a
//! folder in a container, which `koyo` answers. Its words, and the command that runs it:
//! `koyo container exec [--terminal] [--plain] --cwd <folder> -- <program> [<arg>...]`.

use std::path::Path;

/// The subcommand of `koyo` that runs a program in a container, and its words.
pub const SUBCOMMAND: &str = "container";
pub const EXEC: &str = "exec";
/// The program has a terminal of its own, the size of the one the command runs in.
pub const TERMINAL: &str = "--terminal";
/// The program starts with the base's tools alone, not from a login shell ([`Shell`]).
///
/// [`Shell`]: crate::Shell
pub const PLAIN: &str = "--plain";
/// The program's folder, which names its container.
pub const CWD: &str = "--cwd";
/// What follows is the program and its arguments.
pub const END: &str = "--";

/// What runs `program`, its argv, from a login shell in the folder `cwd`, in the container `cwd`
/// is in: `koyo`, at `koyo`, asked to, with a terminal of its own when `terminal`.
pub fn command(
    koyo: &Path,
    cwd: &Path,
    terminal: bool,
    program: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let koyo = koyo.to_string_lossy().into_owned();
    let mut argv = vec![koyo, SUBCOMMAND.to_owned(), EXEC.to_owned()];
    if terminal {
        argv.push(TERMINAL.to_owned());
    }
    argv.extend([CWD.to_owned(), cwd.to_string_lossy().into_owned(), END.to_owned()]);
    argv.extend(program);
    argv
}
