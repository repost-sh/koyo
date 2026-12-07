//! The settings a released build kept, carried over to keys and ids as the first launch with
//! this one loads them, and written again so the next launch reads them as they are.

use std::path::Path;

use serde_json::json;

use super::super::Settings;
use super::super::file;
use crate::blocking::in_test;
use crate::place::before::stand_in::{
    APP, Asked, FEAT, GONE, elsewhere, id, key, read_json, write_json,
};
use crate::test_support::scratch;

/// The settings in the file at `path` as a launch loads them, with what `asked` names.
fn load(path: &Path, asked: &Asked) -> Settings {
    in_test(|may| file::load(path, &asked.naming(), may))
}

#[test]
fn a_released_builds_settings_are_carried_to_keys_and_ids_once() {
    let path = scratch("carry-settings").join("settings.json");
    write_json(&path, &json!({
        "spaces": [
            { "id": 1, "name": "Space 1", "projects": [APP, GONE, elsewhere(APP)], "selected": APP },
            { "id": 2, "name": "Space 2", "projects": [GONE], "selected": GONE },
        ],
        "project_looks": {
            APP: { "worktrees": [FEAT, "/work/app-old", APP], "folded": true },
            GONE: { "folded": true },
        },
        "project_scripts": {
            APP: [{ "name": "dev", "command": "npm run dev" }],
            GONE: [{ "name": "test", "command": "make test" }],
        },
        "pinned_zone_dismissed": true,
    }));
    let asked = Asked::default();
    let carried = load(&path, &asked);
    assert_eq!(carried.spaces[0].projects, [key()], "this machine's, by its key alone");
    assert_eq!(carried.spaces[0].selected, Some(key()));
    assert!(carried.spaces[1].projects.is_empty() && carried.spaces[1].selected.is_none());
    assert_eq!(carried.worktree_order(&key()), [id("feat"), id("main")]);
    assert!(carried.is_folded(&key()));
    assert_eq!(carried.project_looks.len(), 1, "the gone project's look goes");
    assert_eq!(carried.project_scripts.of(&key())[0].command, "npm run dev");
    assert!(carried.pinned_zone_dismissed, "the rest as it was");
    assert_eq!(asked.asked(), ["projects", APP], "the projects, and the worktrees of the one named");

    let written = std::fs::read(&path).unwrap();
    assert!(written.starts_with(b"{\n  "), "written as the settings are, to be read by a person");
    assert_eq!(read_json(&path)["spaces"][0]["projects"], json!([key()]));
    let again = Asked::default();
    assert_eq!(load(&path, &again), carried);
    assert!(again.asked().is_empty(), "carried already, nothing's asked");
    assert_eq!(std::fs::read(&path).unwrap(), written, "nor written again");
}
