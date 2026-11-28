//! The settings file, watched for edits made outside the app using [`kept_file::watch`].

#[cfg(test)]
use std::fs::File;
#[cfg(test)]
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use futures::StreamExt as _;
use gpui_kit::App;

use super::file::{self, Looked};
use crate::blocking::{self, Blocking};
use crate::kept_file;

/// Watches the file at `path`, last changed at `seen` as the app read it, taking up each edit
/// made outside the app.
pub(super) fn start(path: PathBuf, seen: Option<SystemTime>, cx: &App) {
    let (tell, mut told) = futures::channel::mpsc::unbounded();
    let started = blocking::thread("settings watch", move |may| {
        watch(&path, seen, may, |looked| tell.unbounded_send(looked).is_ok());
    });
    if let Err(error) = started {
        log::warn!("couldn't watch the settings file: {error}");
        return;
    }
    cx.spawn(async move |cx| {
        while let Some(looked) = told.next().await {
            cx.update(|cx| file::take_up(looked, cx));
        }
    })
    .detach();
}

/// Waits on the file at `path`, telling `tell` what it holds each time it changed after `seen`.
pub(super) fn watch(
    path: &Path,
    seen: Option<SystemTime>,
    may: Blocking<'_>,
    mut tell: impl FnMut(Looked) -> bool,
) {
    kept_file::watch::watch(path, seen, may, |modified, may| {
        tell(file::look(path, modified, may))
    });
}

#[cfg(test)]
fn watch_opening(
    path: &Path,
    seen: Option<SystemTime>,
    may: Blocking<'_>,
    mut tell: impl FnMut(Looked) -> bool,
    open: impl FnMut(&Path) -> io::Result<File>,
) {
    kept_file::watch::watch_opening(
        path,
        seen,
        may,
        |modified, may| tell(file::look(path, modified, may)),
        open,
    );
}

#[cfg(test)]
mod tests;
