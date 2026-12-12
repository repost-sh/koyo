//! The person's login shell's environment, read once: an app started from the Dock has none
//! of the shell's, and what Koyo starts for the person finds their tools by it, as a terminal
//! does. Claude Code's variables are read from it (`accounts/environment.rs`), as the agent
//! host reads its own (`koyo-agent-host/src/providers/claude/environment.ts`), and the Editor's
//! server runs in it (`browser/editor/server.rs`). No value is logged. It's read once a
//! process: the person's rc files run once.

use std::io::Read as _;
use std::os::unix::process::CommandExt as _;
use std::process::{Command, Stdio};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

use gpui_kit::App;

use crate::blocking::{self, Blocking};

/// How long the login shell may take to print its environment, as the host allows.
const LOGIN: Duration = Duration::from_secs(5);

/// Reads the login shell's environment once off the main thread, so what asks for it later
/// (the Editor's server, Claude Code's variables) finds it ready.
pub fn warm(cx: &App) {
    blocking::spawn(cx.background_executor(), |may| {
        let _ = environment(may);
    })
    .detach();
}

/// Every variable the login shell has, or failing that the app's own; read the first time
/// it's asked for.
pub fn environment(may: Blocking<'_>) -> &'static [(String, String)] {
    static READ: OnceLock<Vec<(String, String)>> = OnceLock::new();
    READ.get_or_init(|| {
        printed(may)
            .map(|bytes| parse(&bytes))
            .filter(|vars| vars.iter().any(|(name, _)| name == "PATH"))
            .unwrap_or_else(|| {
                log::warn!("the login shell's environment couldn't be read; using the app's");
                std::env::vars().collect()
            })
    })
}

/// The variables `env -0` printed: each `NAME=value`, ended by a NUL.
pub fn parse(printed: &[u8]) -> Vec<(String, String)> {
    printed
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let entry = std::str::from_utf8(entry).ok()?;
            let (name, value) = entry.split_once('=')?;
            (!name.is_empty()).then(|| (name.to_owned(), value.to_owned()))
        })
        .collect()
}

/// `$SHELL -l -c 'env -0'`'s output, within [`LOGIN`].
fn printed(_: Blocking<'_>) -> Option<Vec<u8>> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| "/bin/zsh".to_owned());
    let mut child = Command::new(shell)
        .args(["-l", "-c", "env -0"])
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .inspect_err(|error| log::warn!("couldn't start the login shell: {error}"))
        .ok()?;
    let mut out = child.stdout.take()?;
    let pid = child.id();
    let (sent, got) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        out.read_to_end(&mut bytes).ok();
        child.wait().ok();
        sent.send(bytes).ok();
    });
    if let Ok(bytes) = got.recv_timeout(LOGIN) {
        return Some(bytes);
    }
    // SAFETY: signalling the process group of the shell this function started.
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGKILL);
    }
    log::warn!("the login shell took too long to print its environment");
    None
}
