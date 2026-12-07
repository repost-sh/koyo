//! Finding the agent host's program (`docs/chat.md` 4.1), a compiled Bun program Koyo ships
//! beside its own.

use std::path::{Path, PathBuf};

use crate::blocking::Blocking;
use crate::install;

/// The variable that names the agent host's program in place of the one Koyo ships.
const PROGRAM_VARIABLE: &str = "KOYO_AGENT_HOST";
/// The program's name, beside Koyo's own and where `script/agent-host` builds it.
const NAME: &str = "koyo-agent-host";

/// The agent host's program: where `KOYO_AGENT_HOST` says; beside Koyo's own at the path that
/// stays the same across versions (`install::beside`), in the app's bundle or a Linux install's
/// `current`; or where `script/agent-host` builds it in the checkout, for a debug build. `None`
/// where it's none of them.
pub fn program(may: Blocking<'_>) -> Option<PathBuf> {
    if let Some(program) = std::env::var_os(PROGRAM_VARIABLE) {
        return Some(program.into());
    }
    (install::beside(NAME).ok())
        .filter(|program| shipped(program, may))
        .or_else(|| in_checkout(may))
}

fn shipped(program: &Path, _: Blocking<'_>) -> bool {
    program.is_file()
}

#[cfg(debug_assertions)]
fn in_checkout(_: Blocking<'_>) -> Option<PathBuf> {
    let program = Path::new(env!("KOYO_CHECKOUT"))
        .join("koyo-js/koyo-agent-host/dist")
        .join(NAME);
    program.is_file().then_some(program)
}

#[cfg(not(debug_assertions))]
fn in_checkout(_: Blocking<'_>) -> Option<PathBuf> {
    None
}
