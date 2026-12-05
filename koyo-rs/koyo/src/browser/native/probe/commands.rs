//! The probe's commands as they arrive: a thread of its own watches the command file
//! (`crate::kept_file::watch`, kqueue) and hands over its text each time one is put there, so
//! the app wakes for none while nobody sends one. Reading the file on a timer woke it ten times
//! a second, which every idle measurement of the test Koyo counted as the app's own.

use std::path::{Path, PathBuf};

use futures::channel::mpsc::{UnboundedReceiver, unbounded};

use crate::blocking::{self, Blocking};

/// The text of each command file put in `folder` from now on, taken out of the folder as it's
/// read.
pub(super) fn arriving(folder: PathBuf) -> UnboundedReceiver<String> {
    let (sender, commands) = unbounded();
    let started = blocking::thread("probe-commands", move |may| {
        let cmd = folder.join("cmd");
        crate::kept_file::watch::watch(&cmd, None, may, |_, may| match take(&cmd, may) {
            Some(text) => sender.unbounded_send(text).is_ok(),
            None => !sender.is_closed(),
        });
    });
    if let Err(error) = started {
        log::error!("no thread for the probe's commands: {error}");
    }
    commands
}

/// The command file's text, the file taken out, if there's one.
fn take(cmd: &Path, _: Blocking<'_>) -> Option<String> {
    let text = std::fs::read_to_string(cmd).ok()?;
    let _ = std::fs::remove_file(cmd);
    Some(text)
}
