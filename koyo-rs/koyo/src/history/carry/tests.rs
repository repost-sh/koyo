//! The history a released build kept, carried over to keys and ids as the first launch with this
//! one reads it, and written again so the next launch reads it as it is.

use std::path::Path;

use serde_json::json;

use super::super::{History, read};
use crate::blocking::in_test;
use crate::place::before::stand_in::{
    APP, Asked, FEAT, GONE, elsewhere, id, key, read_json, write_json,
};
use crate::test_support::scratch;

fn read_with(path: &Path, asked: &Asked) -> History {
    in_test(|may| read(path, &asked.naming(), may)).expect("the history")
}

#[test]
fn a_released_builds_history_is_carried_to_keys_and_ids_once() {
    let path = scratch("carry-history").join("history.json");
    write_json(&path, &json!({ "entries": [
        {
            "kind": "command", "text": "make", "uses": [], "count": 1,
            "worktrees": [FEAT, GONE, elsewhere(FEAT), FEAT], "projects": [APP, GONE],
        },
        { "kind": "page", "text": "https://a.test/", "uses": [], "count": 1 },
    ] }));
    let asked = Asked::default();
    let history = read_with(&path, &asked);
    let entry = &history.entries[0];
    assert_eq!(entry.worktrees, [id("feat")], "each once; the rest go");
    assert_eq!(entry.projects, [key()]);
    assert_eq!(entry.text, "make");
    assert_eq!(history.entries[1].text, "https://a.test/", "an entry of no place as it was");
    assert_eq!(asked.asked(), ["projects", APP]);
    assert_eq!(read_json(&path)["entries"][0]["worktrees"], json!(["feat"]));

    let written = std::fs::read(&path).unwrap();
    let again = Asked::default();
    assert_eq!(read_with(&path, &again).entries, history.entries);
    assert!(again.asked().is_empty(), "carried already, nothing's asked");
    assert_eq!(std::fs::read(&path).unwrap(), written, "nor written again");
}
