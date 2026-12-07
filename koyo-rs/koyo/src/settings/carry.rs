//! The settings file carried over from host and path to keys and ids, once, as the settings load
//! it at launch (`file::load`, `docs/hosts.md` 3.2): the projects of each space and the one it
//! shows, and each project's look and scripts, which the builds before kept by the project's main
//! checkout, released builds in maps keyed by it. Each project is named by its key, a look's
//! worktrees by their ids; what names no project or worktree of this machine's goes. The rest of
//! the file is left as it was.

use std::path::PathBuf;

use serde_json::{Map, Value};

use super::objects_within;
use crate::place::before::{self, Naming};

#[cfg(test)]
mod tests;

/// Settings that were maps keyed by a project's main checkout, and became lists of entries each
/// naming its project: each with the key its value goes under in the entry, none where the value
/// is the entry itself.
const BY_PROJECT: [(&str, Option<&str>); 2] =
    [("project_looks", None), ("project_scripts", Some("scripts"))];

/// Carries `value`, the settings file as it's read, over with what `naming` names, if it names a
/// project as the builds before did: whether it did.
pub(super) fn carried(value: &mut Value, naming: &Naming<'_>) -> bool {
    let mut carried = by_project(value);
    for space in objects_within(value, &["spaces"]) {
        if let Some(Value::Array(projects)) = space.get_mut("projects")
            && projects.iter().any(before::names_before)
        {
            *projects = projects.iter().filter_map(|project| naming.key_of(project)).collect();
            carried = true;
        }
        if let Some(selected) = space.get_mut("selected")
            && before::names_before(selected)
        {
            *selected = naming.key_of(selected).unwrap_or(Value::Null);
            carried = true;
        }
    }
    for (list, _) in BY_PROJECT {
        for entry in objects_within(value, &[list]) {
            carried |= entry_carried(entry, naming);
        }
        if let Some(Value::Array(entries)) = value.get_mut(list) {
            entries.retain(|entry| entry.get("project").is_some());
        }
    }
    carried
}

/// Each map of [`BY_PROJECT`] the file holds becomes the list the builds after it keep: an entry
/// for each project, named by its main checkout as they named it. Whether there was one.
fn by_project(value: &mut Value) -> bool {
    let Some(object) = value.as_object_mut() else {
        return false;
    };
    let mut carried = false;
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
        carried = true;
    }
    carried
}

/// `entry`, a look or scripts, named by its project's key, a look's worktrees by their ids, if it
/// names its project as the builds before did: whether it did. One that names no project of this
/// machine's is left with none, to go.
fn entry_carried(entry: &mut Map<String, Value>, naming: &Naming<'_>) -> bool {
    let Some(project) = entry.remove("project") else {
        return false;
    };
    if !before::names_before(&project) {
        entry.insert("project".to_owned(), project);
        return false;
    }
    let Some(key) = naming.key_of(&project) else {
        return true;
    };
    let projects: Vec<PathBuf> = before::here(&project).into_iter().collect();
    if let Some(Value::Array(worktrees)) = entry.get_mut("worktrees") {
        *worktrees = worktrees.iter().filter_map(|path| naming.id_of(path, &projects)).collect();
    }
    entry.insert("project".to_owned(), key);
    true
}
