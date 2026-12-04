//! The probe's commands as they arrive: a thread of its own waits on the probe's folder through
//! kqueue and hands over the command file's text each time one is put there, so the app wakes
//! for none while nobody sends one. Reading the file on a timer woke it ten times a second,
//! which every idle measurement of the test Koyo counted as the app's own.

use std::io;
use std::path::{Path, PathBuf};

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use kqueue::{EventData, EventFilter, FilterFlag, Watcher};

use crate::blocking::{self, Blocking};

/// The text of each command file put in `folder` from now on, taken out of the folder as it's
/// read.
pub(super) fn arriving(folder: PathBuf) -> UnboundedReceiver<String> {
    let (sender, commands) = unbounded();
    let started = blocking::thread("probe-commands", move |may| {
        let watcher = match watch(&folder) {
            Ok(watcher) => watcher,
            Err(error) => {
                log::error!("the probe can't watch {}: {error}", folder.display());
                return;
            }
        };
        let cmd = folder.join("cmd");
        loop {
            if let Some(text) = take(&cmd, may) {
                if sender.unbounded_send(text).is_err() {
                    return;
                }
                continue;
            }
            if let Err(error) = settle(&watcher) {
                log::error!("the probe stopped watching {}: {error}", folder.display());
                return;
            }
        }
    });
    if let Err(error) = started {
        log::error!("no thread for the probe's commands: {error}");
    }
    commands
}

/// A watch on `folder`'s entries: a file put there, renamed into it or taken out.
fn watch(folder: &Path) -> io::Result<Watcher> {
    let mut watcher = Watcher::new()?;
    watcher.add_filename(folder, EventFilter::EVFILT_VNODE, FilterFlag::NOTE_WRITE)?;
    watcher.watch()?;
    Ok(watcher)
}

/// Waits until the folder's entries change.
fn settle(watcher: &Watcher) -> io::Result<()> {
    loop {
        match watcher.poll_forever(None).map(|event| event.data) {
            Some(EventData::Error(error)) if error.kind() == io::ErrorKind::Interrupted => {}
            Some(EventData::Error(error)) => return Err(error),
            _ => return Ok(()),
        }
    }
}

/// The command file's text, the file taken out, if there's one.
fn take(cmd: &Path, _: Blocking<'_>) -> Option<String> {
    let text = std::fs::read_to_string(cmd).ok()?;
    let _ = std::fs::remove_file(cmd);
    Some(text)
}
