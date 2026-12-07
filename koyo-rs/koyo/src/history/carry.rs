//! The history carried over from host and path to keys and ids, once, as the app launches
//! (`crate::shell::carry_over`): the checkouts each entry was used in lately, and their projects,
//! which the builds before kept by their folders and main checkouts. They're named by their ids and
//! keys; what names no worktree or project of this machine's goes.

use std::path::Path;

use serde_json::Value;

use super::FILE;
use crate::blocking::Blocking;
use crate::kept_file;
use crate::place::before::{Before, Names, Naming};

/// Carries the history in the data folder `data` over, if an entry names its places as the
/// builds before did, and writes it again: from then on none does.
pub fn carry(data: &Path, naming: &mut Naming<'_>, may: Blocking<'_>) {
    let path = data.join(FILE);
    let Some(mut value) = kept_file::read::<Value>(&path, may) else {
        return;
    };
    let entries = || (value.get("entries").and_then(Value::as_array)).into_iter().flatten();
    if !entries().any(holds_before) {
        return;
    }
    let names = naming.names();
    if let Some(Value::Array(entries)) = value.get_mut("entries") {
        for entry in entries.iter_mut().filter(|entry| holds_before(entry)) {
            carried(entry, names);
        }
    }
    if let Some(json) = kept_file::encode(&value) {
        kept_file::write_atomic(&path, &json, may);
        log::info!("carried {} over to projects' keys and worktrees' ids", path.display());
    }
}

/// Whether `entry` names the projects it was used in as the builds before did, by their main
/// checkouts, and with them the checkouts by their folders.
fn holds_before(entry: &Value) -> bool {
    let mut projects = (entry.get("projects").and_then(Value::as_array)).into_iter().flatten();
    projects.any(|project| serde_json::from_value::<Before>(project.clone()).is_ok())
}

/// `entry`'s checkouts named by their ids and its projects by their keys, as `names` has them,
/// and what it doesn't name dropped.
fn carried(entry: &mut Value, names: &Names) {
    if let Some(places) = entry.get_mut("worktrees") {
        *places = named(places, |before| serde_json::to_value(names.id(before)?).ok());
    }
    if let Some(places) = entry.get_mut("projects") {
        *places = named(places, |before| serde_json::to_value(names.key(before)?).ok());
    }
}

/// The places `list` names as the builds before did, as `name` names each now, each once, in
/// their order; those it names nothing dropped.
fn named(list: &Value, name: impl Fn(&Before) -> Option<Value>) -> Value {
    let places = list.as_array().into_iter().flatten();
    let before = places.filter_map(|place| serde_json::from_value::<Before>(place.clone()).ok());
    let mut named: Vec<Value> = Vec::new();
    for value in before.filter_map(|before| name(&before)) {
        if !named.contains(&value) {
            named.push(value);
        }
    }
    Value::Array(named)
}
