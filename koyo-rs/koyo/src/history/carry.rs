//! The history carried over from host and path to keys and ids, once, as it's read at launch
//! (`docs/hosts.md` 3.2): the checkouts each entry was used in lately, and their projects, which
//! the builds before kept by their folders and main checkouts. They're named by their ids and
//! keys; what names no worktree or project of this machine's goes.

use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::place::before::{self, Naming};
use crate::settings::objects_within;

#[cfg(test)]
mod tests;

/// Carries `value`, the history as it's read, over with what `naming` names, if an entry names
/// its places as the builds before did: whether one did.
pub(super) fn carried(value: &mut Value, naming: &Naming<'_>) -> bool {
    let mut carried = false;
    for entry in objects_within(value, &["entries"]) {
        carried |= entry_carried(entry, naming);
    }
    carried
}

/// `entry`'s checkouts named by their ids and its projects by their keys, if it names the
/// projects it was used in as the builds before did, by their main checkouts, and with them the
/// checkouts by their folders: whether it did. What `naming` doesn't name goes.
fn entry_carried(entry: &mut Map<String, Value>, naming: &Naming<'_>) -> bool {
    let Some(Value::Array(projects)) = entry.get("projects") else {
        return false;
    };
    if !projects.iter().any(before::names_before) {
        return false;
    }
    let folders: Vec<PathBuf> = projects.iter().filter_map(before::here).collect();
    if let Some(places) = entry.get_mut("worktrees") {
        *places = named(places, |place| naming.id_of(place, &folders));
    }
    if let Some(places) = entry.get_mut("projects") {
        *places = named(places, |place| naming.key_of(place));
    }
    true
}

/// The places `list` names, as `name` names each now, each once, in their order; those it names
/// nothing dropped.
fn named(list: &Value, name: impl Fn(&Value) -> Option<Value>) -> Value {
    let mut named: Vec<Value> = Vec::new();
    for value in list.as_array().into_iter().flatten().filter_map(name) {
        if !named.contains(&value) {
            named.push(value);
        }
    }
    Value::Array(named)
}
