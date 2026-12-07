//! The files a released build kept, carried over to keys and ids the first time the app launches
//! with this one, and written again so a second launch has nothing to carry: this machine's
//! projects and worktrees named as its service names them, the rest gone, another host's too.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use koyo_workspace_control::{Head, Key, Project, Worktree, WorktreeId};
use serde_json::{Value, json};

use super::carry_files;
use crate::blocking::in_test;
use crate::place::HostId;
use crate::place::before::{Names, Naming};
use crate::settings::Settings;
use crate::shell::kept::{Kept, KeptPane, KeptTree};
use crate::test_support::scratch;

/// This machine's project's main checkout, and a worktree of it.
const APP: &str = "/work/app";
const FEAT: &str = "/work/app-feat";
/// A project this machine's service doesn't list.
const GONE: &str = "/work/gone";

fn key() -> Key {
    Key::Remote {
        remote: "github.com/me/app".into(),
    }
}

fn id(name: &str) -> WorktreeId {
    WorktreeId(name.into())
}

/// What this machine's service names: the project at [`APP`], its main checkout and [`FEAT`].
fn names() -> Names {
    let worktree = |name: &str, path: &str, main| Worktree {
        id: id(name),
        path: path.into(),
        head: Head::Branch(name.into()),
        main,
    };
    let project = Project {
        path: APP.into(),
        key: key(),
        name: "app".into(),
    };
    Names::new(vec![(project, vec![worktree("main", APP, true), worktree("feat", FEAT, false)])])
}

/// A place on another host, as development builds of hosts wrote it.
fn elsewhere(path: &str) -> Value {
    json!({ "host": "4f2a", "path": path })
}

fn page(url: &str) -> KeptTree {
    KeptTree::Pane(KeptPane::Page {
        url: url.into(),
        title: String::new(),
        by_agent: false,
        session: koyo_browser_ipc::Session::default(),
    })
}

/// Carries the settings file `settings` and the data folder `data` over, this machine's service
/// naming [`names`]: how many times it was asked.
fn carry((settings, data): (&Path, &Path)) -> usize {
    let asked = Cell::new(0);
    let ask = || {
        asked.set(asked.get() + 1);
        names()
    };
    in_test(|may| carry_files((Some(settings), Some(data)), &[], &mut Naming::new(ask), may));
    asked.get()
}

fn write(path: &Path, value: &Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// A data folder and a settings file holding what a released build kept: the spaces, looks and
/// scripts; the window; the history; the drafts, this machine's and a member's; the profiles;
/// the pinned pages. Each names [`APP`] and its worktrees, [`GONE`] and another host's places.
fn released(name: &str) -> (PathBuf, PathBuf) {
    let data = scratch(name);
    let settings = data.join("settings.json");
    write(&settings, &json!({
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
    let tabs = |urls: &[&str]| urls.iter().map(|url| page(url)).collect::<Vec<_>>();
    write(&data.join("window.json"), &json!({
        "projects": [{ "project": APP, "checkout": FEAT }],
        "checkouts": [
            { "project": APP, "checkout": FEAT, "shown": 1, "collapsed": true,
              "tabs": tabs(&["https://a.test/", "https://b.test/"]) },
            { "project": GONE, "checkout": GONE, "tabs": tabs(&["https://gone.test/"]) },
            { "host": "4f2a", "project": APP, "checkout": APP, "tabs": tabs(&["https://x.test/"]) },
        ],
        "spaces": [{ "space": 1, "tabs": [
            { "url": "https://loose.test/", "project": APP },
            { "url": "https://none.test/", "project": GONE },
        ] }],
    }));
    write(&data.join("history.json"), &json!({ "entries": [{
        "kind": "command", "text": "make", "uses": [], "count": 1,
        "worktrees": [FEAT, GONE, elsewhere(FEAT), FEAT], "projects": [APP, GONE],
    }] }));
    let drafts = |of: Value| json!([[of, { "text": "hi" }], [{ "thread": "t1" }, { "text": "so" }]]);
    write(&data.join("chat-drafts/drafts.json"), &drafts(json!({ "newChat": FEAT })));
    write(&data.join("hosts/4f2a/chat-drafts/drafts.json"), &drafts(json!({ "newChat": FEAT })));
    write(&data.join("browser-profiles.json"), &json!({
        "made": [{ "id": "p1", "name": "Work" }],
        "projects": { APP: "p1", GONE: "p1" },
    }));
    write(&data.join("pinned-tabs.json"), &json!({ "version": 1, "tabs": [
        { "url": "https://pin.test/", "pinnedUrl": "https://pin.test/", "project": APP },
    ] }));
    (settings, data)
}

#[test]
fn a_released_builds_files_are_carried_to_keys_and_ids_once() {
    let (settings, data) = released("carry-released");
    assert_eq!(carry((&settings, &data)), 1, "the service asked once, for every file");

    let carried: Settings = serde_json::from_value(read(&settings)).unwrap();
    assert_eq!(carried.spaces[0].projects, [key()], "this machine's, by its key alone");
    assert_eq!(carried.spaces[0].selected, Some(key()));
    assert!(carried.spaces[1].projects.is_empty() && carried.spaces[1].selected.is_none());
    assert_eq!(carried.worktree_order(&key()), [id("feat"), id("main")]);
    assert!(carried.is_folded(&key()));
    assert_eq!(carried.project_looks.len(), 1, "the gone project's look goes");
    assert_eq!(carried.project_scripts.of(&key())[0].command, "npm run dev");
    assert!(carried.pinned_zone_dismissed, "the rest as it was");

    let window: Kept = serde_json::from_value(read(&data.join("window.json"))).unwrap();
    let [project] = &window.projects[..] else { panic!("{window:?}") };
    assert_eq!((&project.key, project.name.as_str()), (&key(), "app"));
    let hosts: Vec<_> = (project.hosts.iter()).map(|held| (held.host, held.path.as_path())).collect();
    assert_eq!(hosts, [(HostId::This, Path::new(APP))]);
    assert_eq!(project.selected, Some(id("feat")));
    let worktrees: Vec<_> = (project.worktrees.iter())
        .map(|worktree| (&worktree.id, worktree.path.to_str().unwrap(), worktree.main))
        .collect();
    assert_eq!(worktrees, [(&id("main"), APP, true), (&id("feat"), FEAT, false)]);
    let feat = &project.worktrees[1];
    assert_eq!((feat.shown, feat.collapsed), (1, true));
    assert_eq!(feat.tabs, [page("https://a.test/"), page("https://b.test/")]);
    assert!(project.worktrees[0].tabs.is_empty(), "another host's tabs go");
    let loose: Vec<_> = window.spaces[0].tabs.iter().map(|tab| tab.project.clone()).collect();
    assert_eq!(loose, [Some(key()), None]);

    let entry = &read(&data.join("history.json"))["entries"][0];
    assert_eq!(entry["worktrees"], json!(["feat"]), "each once; the rest go");
    assert_eq!(entry["projects"], json!([key()]));
    assert_eq!(entry["text"], "make");

    let thread = json!([{ "thread": "t1" }, { "text": "so" }]);
    let drafts = read(&data.join("chat-drafts/drafts.json"));
    assert_eq!(drafts, json!([[{ "newChatOf": "feat" }, { "text": "hi" }], thread]));
    let theirs = read(&data.join("hosts/4f2a/chat-drafts/drafts.json"));
    assert_eq!(theirs, json!([thread]), "a member's folder is no worktree of this machine's");

    let profiles = read(&data.join("browser-profiles.json"));
    assert_eq!(profiles["projects"], json!([{ "project": key(), "profile": "p1" }]));
    let pinned = read(&data.join("pinned-tabs.json"));
    assert_eq!(pinned["tabs"][0]["project"], json!(key()));

    let files = ["settings.json", "window.json", "history.json", "chat-drafts/drafts.json"];
    let before: Vec<_> = files.iter().map(|file| std::fs::read(data.join(file)).unwrap()).collect();
    assert_eq!(carry((&settings, &data)), 0, "carried already, nothing's asked");
    let after: Vec<_> = files.iter().map(|file| std::fs::read(data.join(file)).unwrap()).collect();
    assert_eq!(before, after, "nor carried again");
}

/// With no window file, the pages the builds before those kept in their own file come back in
/// it, each a tab of its own on its worktree, and that file is left for a build that reads it.
#[test]
fn the_pages_of_the_builds_before_the_window_file_come_back_in_it() {
    let data = scratch("carry-browser-tabs");
    let settings = data.join("settings.json");
    let pages = json!({ "checkouts": [{
        "project": APP, "checkout": FEAT,
        "tabs": [
            { "url": "https://example.com/", "title": "Example" },
            { "url": "http://localhost:3000/" },
        ],
    }] });
    write(&data.join("browser-tabs.json"), &pages);
    assert_eq!(carry((&settings, &data)), 1);
    let window: Kept = serde_json::from_value(read(&data.join("window.json"))).unwrap();
    let tabs: Vec<_> = (window.projects.iter())
        .flat_map(|project| &project.worktrees)
        .map(|worktree| (worktree.id.clone(), worktree.tabs.len()))
        .collect();
    assert_eq!(tabs, [(id("main"), 0), (id("feat"), 2)]);
    assert_eq!(read(&data.join("browser-tabs.json")), pages, "left as it was");
    assert_eq!(carry((&settings, &data)), 0, "the window's file read from then on");
}
