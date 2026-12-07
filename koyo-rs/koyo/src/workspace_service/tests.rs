use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;
use crate::blocking::in_test;
use crate::test_support::scratch;

/// What the app kept of the host's settings is in the service's store before the service first
/// starts: the store, as starting the service finds it, holds what the settings file held; and
/// it's carried once.
#[test]
fn what_the_app_kept_is_in_the_store_before_the_service_first_starts() {
    let root = scratch("ws-carry-order");
    let settings = root.join("settings.json");
    let file = json!({ "projects": ["/src/app", "/src/site"], "worktrees_dir": "/work", "space": 0 });
    std::fs::write(&settings, file.to_string()).unwrap();
    let dir = WorkspaceDir::at(root.join("workspace"));
    let found = Arc::new(Mutex::new(None));
    let (store, finding) = (dir.clone(), Arc::clone(&found));
    let start = move || {
        let read = |path: PathBuf| -> Option<Value> {
            serde_json::from_slice(&std::fs::read(path).ok()?).ok()
        };
        *finding.lock().unwrap() = Some((read(store.projects()), read(store.settings())));
        Command::new("/nonexistent/koyo")
    };
    let (own, carried) = in_test(|may| own_service(dir, Some(&settings), start, may));
    assert_eq!(carried, [PathBuf::from("/src/app"), PathBuf::from("/src/site")]);
    assert!(own.connect().is_err(), "no program runs as the service here");
    let (projects, kept) = found.lock().unwrap().take().expect("the service was started");
    let projects = projects.expect("the store was written");
    let written = projects["projects"].as_array().expect("a list of projects");
    let paths: Vec<&str> = written.iter().filter_map(|p| p["path"].as_str()).collect();
    assert_eq!(paths, ["/src/app", "/src/site"], "in the order the app kept them");
    assert!(
        written.iter().all(|p| p["key"]["kind"] == "minted"),
        "each with a key of its own until the service reads its remote: {projects}"
    );
    assert_eq!(kept, Some(json!({ "worktreesDir": "/work" })));

    let never = || Command::new("/nonexistent/koyo");
    let again = in_test(|may| own_service(own.dir().clone(), Some(&settings), never, may));
    assert!(again.1.is_empty(), "once: the store keeps the host's own now");
}
