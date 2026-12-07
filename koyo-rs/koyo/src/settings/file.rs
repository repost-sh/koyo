//! The settings file: read at startup, taken up again when it's edited outside the app
//! (`watch.rs`), and the JSON written there once changes settle.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui_kit::App;
use serde::Deserialize as _;
use serde_json::Value;

use super::migration::migrate;
use super::{Settings, Store, carry};
use crate::blocking::Blocking;
use crate::kept_file;
use crate::place::before::Naming;
use crate::workspace_service;

/// The file as a look at it found it: when it last changed, and the settings it holds.
pub(super) struct Looked {
    pub modified: Option<SystemTime>,
    pub read: Result<Settings, String>,
}

/// The file at `path`, last changed at `modified`, read.
pub(super) fn look(path: &Path, modified: Option<SystemTime>, may: Blocking<'_>) -> Looked {
    let read = read(path, may);
    Looked { modified, read }
}

/// Takes up an edit made to the file outside the app since it was last read or written,
/// unless a change made in the app is still to be written; an edit that doesn't read as
/// settings, as one half done may not, is noted and left until the next.
pub(super) fn take_up(looked: Looked, cx: &mut App) {
    let store = cx.global::<Store>();
    let Some(path) = store.path.clone().filter(|_| !store.file.borrow().unsaved) else {
        return;
    };
    if looked.modified == store.file.borrow().seen {
        return;
    }
    store.file.borrow_mut().seen = looked.modified;
    let held: Vec<_> = (workspace_service::known_projects(cx).into_iter())
        .map(|(key, _)| key)
        .collect();
    let settings = looked.read.map(|mut settings| {
        settings.reconcile_spaces(&held);
        settings
    });
    match settings {
        Ok(settings) if settings != cx.global::<Store>().settings => {
            cx.global_mut::<Store>().settings = settings;
        }
        Ok(_) => {}
        Err(error) => log::warn!("not taking up {}: {error}", path.display()),
    }
}

/// When the file at `path` last changed, if it's there.
pub(super) fn modified(path: &Path, _: Blocking<'_>) -> Option<SystemTime> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

/// The settings in the file at `path`.
pub(super) fn read(path: &Path, may: Blocking<'_>) -> Result<Settings, String> {
    settings(&read_value(path, may)?)
}

/// What the file at `path` holds, brought to what the app has now (`migrate`).
fn read_value(path: &Path, _: Blocking<'_>) -> Result<Value, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let mut value = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    migrate(&mut value);
    Ok(value)
}

/// `value` read as settings.
fn settings(value: &Value) -> Result<Settings, String> {
    let mut settings = Settings::deserialize(value).map_err(|error| error.to_string())?;
    settings.list_every_server();
    Ok(settings)
}

/// The settings in the file at `path` as the app launches: carried over first, with what
/// `naming` names, if they're kept as the builds before kept them, and written so (`carry`);
/// the defaults for a missing or unreadable file.
pub(super) fn load(path: &Path, naming: &Naming<'_>, may: Blocking<'_>) -> Settings {
    let read = read_value(path, may).and_then(|mut value| {
        settings(&value).or_else(|unread| {
            let carry = |value: &mut Value| carry::carried(value, naming);
            let carried =
                kept_file::carry_over(path, &mut value, carry, serde_json::to_vec_pretty, may);
            if carried { settings(&value) } else { Err(unread) }
        })
    });
    match read {
        Ok(settings) => settings,
        Err(_) if !path.exists() => Settings::default(),
        Err(error) => {
            log::warn!("ignoring unreadable {}: {error}", path.display());
            Settings::default()
        }
    }
}

/// What's still to be written as the app quits, and the save waiting is let go: nothing, once
/// the last change is saved.
pub(super) fn due_at_quit(cx: &mut App) -> Option<(PathBuf, Vec<u8>)> {
    let unsaved = {
        let mut file = cx.global::<Store>().file.borrow_mut();
        file.pending = None;
        file.unsaved
    };
    if unsaved { encode(cx) } else { None }
}

/// The settings file's path and the JSON to write there.
pub(super) fn encode(cx: &mut App) -> Option<(PathBuf, Vec<u8>)> {
    let store = cx.global::<Store>();
    let path = store.path.clone()?;
    match serde_json::to_vec_pretty(&store.settings) {
        Ok(json) => Some((path, json)),
        Err(error) => {
            log::error!("couldn't encode the settings: {error}");
            None
        }
    }
}
