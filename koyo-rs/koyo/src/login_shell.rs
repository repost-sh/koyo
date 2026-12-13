//! The person's login shell's environment, read once: an app started from the Dock has none
//! of the shell's, and what Koyo starts for the person finds their tools by it, as a terminal
//! does. The Editor's server runs in it (`browser/editor/server.rs`). It's read as every Koyo
//! daemon reads it (`koyo_daemon::login`), once a process: the person's rc files run once. No
//! value is logged.

use std::ffi::OsString;
use std::sync::OnceLock;

use gpui_kit::App;

use crate::blocking::{self, Blocking};

/// Reads the login shell's environment once off the main thread, so what asks for it later
/// (the Editor's server) finds it ready.
pub fn warm(cx: &App) {
    blocking::spawn(cx.background_executor(), |may| {
        let _ = environment(may);
    })
    .detach();
}

/// Every variable the login shell has, or failing that the app's own; read the first time
/// it's asked for.
pub fn environment(_: Blocking<'_>) -> &'static [(OsString, OsString)] {
    static READ: OnceLock<Vec<(OsString, OsString)>> = OnceLock::new();
    READ.get_or_init(|| {
        koyo_daemon::login::of_user().unwrap_or_else(|error| {
            log::warn!("the login shell's environment couldn't be read ({error}); using the app's");
            std::env::vars_os().collect()
        })
    })
}
