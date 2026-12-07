//! The profiles a released build kept, each project's in a map keyed by its main checkout,
//! carried over to a list by the project's key as the first launch with this one reads them, and
//! written again so the next launch reads them as they are.

use std::path::Path;

use gpui_kit::TestAppContext;
use serde_json::json;

use super::super::{OnProfile, get, open};
use crate::blocking::in_test;
use crate::place::before::stand_in::{APP, Asked, GONE, key, read_json, write_json};
use crate::test_support::scratch;

fn open_with(path: &Path, asked: &Asked, cx: &mut TestAppContext) {
    cx.update(|cx| in_test(|may| open(Some(path.to_owned()), &asked.naming(), may, cx)));
}

#[gpui_kit::test]
fn each_projects_profile_kept_by_its_folder_is_listed_by_its_key(cx: &mut TestAppContext) {
    let path = scratch("carry-profiles").join("browser-profiles.json");
    write_json(&path, &json!({
        "made": [{ "id": "p1", "name": "Work" }],
        "projects": { APP: "p1", GONE: "p1" },
    }));
    let asked = Asked::default();
    open_with(&path, &asked, cx);
    let on = OnProfile {
        project: key(),
        profile: "p1".into(),
    };
    let listed = cx.read(|cx| get(cx).projects.clone());
    assert_eq!(listed, std::slice::from_ref(&on), "a gone project's goes");
    assert_eq!(read_json(&path)["projects"], json!([on]));
    assert_eq!(asked.asked(), ["projects"], "no worktree's asked for");

    let written = std::fs::read(&path).unwrap();
    let again = Asked::default();
    open_with(&path, &again, cx);
    assert!(again.asked().is_empty(), "carried already, nothing's asked");
    assert_eq!(std::fs::read(&path).unwrap(), written, "nor written again");
}
