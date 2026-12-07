//! The settings file carried over from host and path to keys and ids, once, as the app launches
//! (`crate::shell::carry_over`): the projects of each space and the one it shows, and each
//! project's look and scripts, which the builds before kept by the project's main checkout,
//! released builds in maps keyed by it. Each project is named by its key, a look's worktrees by
//! their ids; what names no project or worktree of this machine's goes. The rest of the file is
//! left as it was, for the settings to read as they start.

use std::path::Path;

use serde_json::{Map, Value};

use crate::blocking::Blocking;
use crate::kept_file;
use crate::place::before::{Before, Names, Naming};

/// Settings that were maps keyed by a project's main checkout, and became lists of entries each
/// naming its project: each with the key its value goes under in the entry, none where the value
/// is the entry itself.
const BY_PROJECT: [(&str, Option<&str>); 2] =
    [("project_looks", None), ("project_scripts", Some("scripts"))];

/// Carries the settings file at `path` over, if it names a project or a worktree as the builds
/// before did, and writes it again: from then on it names none so.
pub fn carry(path: &Path, naming: &mut Naming<'_>, may: Blocking<'_>) {
    let Some(mut value) = kept_file::read::<Value>(path, may) else {
        return;
    };
    if !holds_before(&value) {
        return;
    }
    by_project(&mut value);
    carried(&mut value, naming.names());
    match serde_json::to_vec_pretty(&value) {
        Ok(json) => {
            kept_file::write_atomic(path, &json, may);
            log::info!("carried {} over to projects' keys and worktrees' ids", path.display());
        }
        Err(error) => log::error!("couldn't write {} carried over: {error}", path.display()),
    }
}

/// Whether `value` names a project as the builds before did: a space's, a look's or scripts'
/// project by its main checkout, or looks or scripts in a map keyed by it.
fn holds_before(value: &Value) -> bool {
    let is_before = |value: &Value| serde_json::from_value::<Before>(value.clone()).is_ok();
    let spaces = entries(value, "spaces").any(|space| {
        let projects = (space.get("projects").and_then(Value::as_array)).into_iter().flatten();
        projects.chain(space.get("selected")).any(is_before)
    });
    let by_project = BY_PROJECT.iter().any(|(key, _)| {
        value.get(key).is_some_and(Value::is_object)
            || entries(value, key).any(|entry| entry.get("project").is_some_and(is_before))
    });
    spaces || by_project
}

/// The entries of the list under `key` in `value`.
fn entries<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    (value.get(key).and_then(Value::as_array)).into_iter().flatten()
}

/// Each map of [`BY_PROJECT`] the file holds becomes the list the builds after it keep: an entry
/// for each project, named by its main checkout as they named it.
fn by_project(value: &mut Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    for (key, under) in BY_PROJECT {
        let Some(map) = object.get_mut(key).and_then(Value::as_object_mut) else {
            continue;
        };
        let entries = std::mem::take(map).into_iter().map(|(project, kept)| {
            let mut entry = match (under, kept) {
                (Some(under), kept) => Map::from_iter([(under.to_owned(), kept)]),
                (None, Value::Object(entry)) => entry,
                (None, _) => Map::new(),
            };
            entry.insert("project".to_owned(), Value::String(project));
            Value::Object(entry)
        });
        object.insert(key.to_owned(), Value::Array(entries.collect()));
    }
}

/// `value`'s projects named by their keys and the looks' worktrees by their ids, as `names` has
/// them, and what it doesn't name dropped.
fn carried(value: &mut Value, names: &Names) {
    for space in entries_mut(value, "spaces") {
        if let Some(Value::Array(projects)) = space.get_mut("projects") {
            *projects = projects.iter().filter_map(|project| key(project, names)).collect();
        }
        if let Some(selected) = space.get_mut("selected").filter(|selected| !selected.is_null()) {
            *selected = key(selected, names).unwrap_or(Value::Null);
        }
    }
    for (list, _) in BY_PROJECT {
        if let Some(Value::Array(listed)) = value.get_mut(list) {
            listed.retain_mut(|entry| carried_entry(entry, names));
        }
    }
}

/// `entry`, a look or scripts, named by its project's key, a look's worktrees by their ids:
/// whether it stays, which it doesn't when it names no project of this machine's.
fn carried_entry(entry: &mut Value, names: &Names) -> bool {
    let Some(project) = entry.get("project") else {
        return false;
    };
    let Ok(before) = serde_json::from_value::<Before>(project.clone()) else {
        return true;
    };
    let Some(project) = names.key(&before).and_then(|key| serde_json::to_value(key).ok()) else {
        return false;
    };
    entry["project"] = project;
    if let Some(Value::Array(worktrees)) = entry.get_mut("worktrees") {
        *worktrees = worktrees.iter().filter_map(|path| id(path, names)).collect();
    }
    true
}

/// `project` named by its key: as it is when it's named so, else the key of the project whose
/// main checkout it names; none when that's no project of this machine's.
fn key(project: &Value, names: &Names) -> Option<Value> {
    match serde_json::from_value::<Before>(project.clone()) {
        Ok(before) => serde_json::to_value(names.key(&before)?).ok(),
        Err(_) => Some(project.clone()),
    }
}

/// The id of the worktree checked out on this machine at the folder `path` names.
fn id(path: &Value, names: &Names) -> Option<Value> {
    let before = serde_json::from_value::<Before>(path.clone()).ok()?;
    serde_json::to_value(names.id(&before)?).ok()
}

/// The entries of the list under `key` in `value`, to change.
fn entries_mut<'a>(value: &'a mut Value, key: &str) -> impl Iterator<Item = &'a mut Value> {
    (value.get_mut(key).and_then(Value::as_array_mut)).into_iter().flatten()
}
